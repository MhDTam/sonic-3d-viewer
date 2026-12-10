use crate::settings::{CameraPreset, ProjectionMode};
use glam::{Mat4, Vec2, Vec3, Vec4};
use sonic_loaders::Aabb;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

#[derive(Clone, Debug)]
pub struct OrbitCamera {
    pub target: Vec3,
    pub target_goal: Vec3,
    pub yaw: f32,
    pub yaw_goal: f32,
    pub pitch: f32,
    pub pitch_goal: f32,
    pub distance: f32,
    pub distance_goal: f32,
    pub fov_degrees: f32,
    pub projection: ProjectionMode,
    pub min_distance: f32,
    pub max_distance: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 0.5, 0.0),
            target_goal: Vec3::new(0.0, 0.5, 0.0),
            yaw: 0.72,
            yaw_goal: 0.72,
            pitch: 0.36,
            pitch_goal: 0.36,
            distance: 3.0,
            distance_goal: 3.0,
            fov_degrees: 38.0,
            projection: ProjectionMode::Perspective,
            min_distance: 0.02,
            max_distance: 500.0,
            near: 0.01,
            far: 200.0,
        }
    }
}

impl OrbitCamera {
    pub fn frame_aabb(&mut self, aabb: Aabb, instant: bool) {
        let center = aabb.center();
        let radius = aabb.radius().max(0.05);
        let half_fov = (self.fov_degrees.to_radians() * 0.5).max(0.15);
        let dist = (radius / half_fov.sin()) * 1.18;

        self.target_goal = center;
        self.distance_goal = dist.clamp(0.05, 10_000.0);
        self.min_distance = (radius * 0.05).max(0.002);
        self.max_distance = (radius * 40.0).max(50.0);
        self.near = (radius * 0.004).max(0.001);
        self.far = (radius * 80.0).max(200.0);

        if instant {
            self.target = self.target_goal;
            self.distance = self.distance_goal;
            self.yaw = self.yaw_goal;
            self.pitch = self.pitch_goal;
        }
    }

    pub fn reset_iso(&mut self, aabb: Aabb) {
        self.set_angles_goal(0.72, 0.36);
        self.frame_aabb(aabb, false);
    }

    pub fn apply_preset(&mut self, preset: CameraPreset) {
        let (yaw, pitch) = match preset {
            CameraPreset::Front => (0.0, 0.0),
            CameraPreset::Back => (PI, 0.0),
            CameraPreset::Right => (FRAC_PI_2, 0.0),
            CameraPreset::Left => (-FRAC_PI_2, 0.0),
            CameraPreset::Top => (0.0, FRAC_PI_2 - 0.004),
            CameraPreset::Bottom => (0.0, -FRAC_PI_2 + 0.004),
            CameraPreset::Iso => (FRAC_PI_4, 0.42),
        };
        self.set_angles_goal(yaw, pitch);
    }

    pub fn set_angles_goal(&mut self, target_yaw: f32, target_pitch: f32) {
        // Shortest-arc yaw wrap normalized cleanly into (-PI, PI]
        let tau = 2.0 * PI;
        let mut diff = (target_yaw - self.yaw).rem_euclid(tau);
        if diff > PI {
            diff -= tau;
        }
        self.yaw_goal = self.yaw + diff;
        self.pitch_goal = target_pitch.clamp(-FRAC_PI_2 + 0.004, FRAC_PI_2 - 0.004);
    }

    /// Standard smooth horizontal WASD + vertical Q/E camera movement:
    /// - W / S: glide horizontally forward / backward along camera XZ facing (never dives into the floor!)
    /// - A / D: strafe horizontally left / right
    /// - E / Q: move smoothly up / down along world Y
    pub fn move_local(&mut self, forward_in: f32, right_in: f32, up_in: f32, dt: f32, fast: bool) {
        let boost = if fast { 2.4 } else { 1.0 };
        let speed = (self.distance * 0.72).max(0.35) * boost * dt;
        let fwd = self.forward_dir();
        let fwd_xz = Vec3::new(fwd.x, 0.0, fwd.z).normalize_or_zero();
        let right = self.right_dir();
        let right_xz = Vec3::new(right.x, 0.0, right.z).normalize_or_zero();
        let delta = fwd_xz * forward_in + right_xz * right_in + Vec3::Y * up_in;
        if delta.length_squared() > 1e-8 {
            self.target_goal += delta.normalize() * speed;
        }
    }

    /// Checks whether the camera is already aligned with `preset` (so clicking the same compass dot flips to opposite!).
    pub fn is_aligned_with(&self, preset: CameraPreset) -> bool {
        let expected = match preset {
            CameraPreset::Front => Vec3::Z,
            CameraPreset::Back => -Vec3::Z,
            CameraPreset::Right => Vec3::X,
            CameraPreset::Left => -Vec3::X,
            CameraPreset::Top => Vec3::Y,
            CameraPreset::Bottom => -Vec3::Y,
            CameraPreset::Iso => return false,
        };
        let cur = (self.eye_position() - self.target).normalize_or_zero();
        cur.dot(expected) > 0.985
    }

    pub fn opposite_preset(preset: CameraPreset) -> CameraPreset {
        match preset {
            CameraPreset::Front => CameraPreset::Back,
            CameraPreset::Back => CameraPreset::Front,
            CameraPreset::Right => CameraPreset::Left,
            CameraPreset::Left => CameraPreset::Right,
            CameraPreset::Top => CameraPreset::Bottom,
            CameraPreset::Bottom => CameraPreset::Top,
            CameraPreset::Iso => CameraPreset::Iso,
        }
    }

    pub fn orbit(&mut self, delta_x: f32, delta_y: f32) {
        let sensitivity = 0.0062;
        self.yaw_goal -= delta_x * sensitivity;
        self.pitch_goal = (self.pitch_goal + delta_y * sensitivity)
            .clamp(-FRAC_PI_2 + 0.004, FRAC_PI_2 - 0.004);
    }

    pub fn pan(&mut self, delta_x: f32, delta_y: f32, viewport_height: f32) {
        let h = viewport_height.max(1.0);
        let half_fov = (self.fov_degrees.to_radians() * 0.5).tan();
        let world_per_pixel = (2.0 * self.distance * half_fov) / h;

        let right = self.right_dir();
        let up = self.up_dir();
        self.target_goal -= right * (delta_x * world_per_pixel);
        self.target_goal += up * (delta_y * world_per_pixel);
    }

    pub fn zoom(&mut self, scroll_delta: f32) {
        let factor = (-scroll_delta * 0.12).exp();
        self.distance_goal = (self.distance_goal * factor).clamp(self.min_distance, self.max_distance);
    }

    pub fn zoom_factor(&mut self, scale_factor: f32) {
        if scale_factor > 0.001 {
            self.distance_goal =
                (self.distance_goal / scale_factor).clamp(self.min_distance, self.max_distance);
        }
    }

    /// Smoothly interpolates toward goal values. Returns `true` if the camera moved noticeably.
    pub fn update(&mut self, dt: f32) -> bool {
        let alpha = 1.0 - (-18.0 * dt.clamp(0.0001, 0.1)).exp();

        let prev_t = self.target;
        let prev_y = self.yaw;
        let prev_p = self.pitch;
        let prev_d = self.distance;

        self.target = self.target.lerp(self.target_goal, alpha);
        self.yaw += (self.yaw_goal - self.yaw) * alpha;
        self.pitch += (self.pitch_goal - self.pitch) * alpha;
        self.distance += (self.distance_goal - self.distance) * alpha;

        let settled = (self.target_goal - self.target).length_squared() < 1e-8
            && (self.yaw_goal - self.yaw).abs() < 1e-5
            && (self.pitch_goal - self.pitch).abs() < 1e-5
            && (self.distance_goal - self.distance).abs() < 1e-5 * self.distance.max(1.0);

        if settled {
            self.target = self.target_goal;
            self.yaw = self.yaw_goal;
            self.pitch = self.pitch_goal;
            self.distance = self.distance_goal;
        }

        let moved = (self.target - prev_t).length_squared() > 1e-10
            || (self.yaw - prev_y).abs() > 1e-6
            || (self.pitch - prev_p).abs() > 1e-6
            || (self.distance - prev_d).abs() > 1e-6;

        moved || !settled
    }

    pub fn eye_position(&self) -> Vec3 {
        let cos_p = self.pitch.cos();
        let offset = Vec3::new(
            self.yaw.sin() * cos_p,
            self.pitch.sin(),
            self.yaw.cos() * cos_p,
        ) * self.distance;
        self.target + offset
    }

    pub fn forward_dir(&self) -> Vec3 {
        (self.target - self.eye_position()).normalize_or_zero()
    }

    pub fn right_dir(&self) -> Vec3 {
        self.forward_dir().cross(Vec3::Y).normalize_or_zero()
    }

    pub fn up_dir(&self) -> Vec3 {
        self.right_dir().cross(self.forward_dir()).normalize_or_zero()
    }

    pub fn view_matrix(&self) -> Mat4 {
        Mat4::look_at_rh(self.eye_position(), self.target, Vec3::Y)
    }

    pub fn proj_matrix(&self, aspect: f32) -> Mat4 {
        let aspect = aspect.max(0.01);
        match self.projection {
            ProjectionMode::Perspective => {
                Mat4::perspective_rh(self.fov_degrees.to_radians(), aspect, self.near, self.far)
            }
            ProjectionMode::Orthographic => {
                let half_h = self.distance * (self.fov_degrees.to_radians() * 0.5).tan();
                let half_w = half_h * aspect;
                Mat4::orthographic_rh(-half_w, half_w, -half_h, half_h, -self.far * 0.5, self.far)
            }
        }
    }

    pub fn view_proj_matrix(&self, aspect: f32) -> Mat4 {
        self.proj_matrix(aspect) * self.view_matrix()
    }

    /// Returns a world-space ray `(origin, direction)` for screen coordinates in pixels.
    pub fn screen_ray(&self, px: f32, py: f32, width: f32, height: f32) -> (Vec3, Vec3) {
        let ndc_x = (px / width.max(1.0)) * 2.0 - 1.0;
        let ndc_y = 1.0 - (py / height.max(1.0)) * 2.0;
        let inv_vp = self.view_proj_matrix(width / height.max(1.0)).inverse();

        let near_p = inv_vp * Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
        let far_p = inv_vp * Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
        let near_w = near_p.truncate() / near_p.w.max(1e-6);
        let far_w = far_p.truncate() / far_p.w.max(1e-6);
        let dir = (far_w - near_w).normalize_or_zero();
        (near_w, dir)
    }

    /// Projects a 3D world point to 2D pixel screen coordinates `(x, y)`.
    pub fn project_to_screen(&self, world: Vec3, width: f32, height: f32) -> Option<Vec2> {
        let aspect = width / height.max(1.0);
        let clip = self.view_proj_matrix(aspect) * Vec4::new(world.x, world.y, world.z, 1.0);
        if clip.w <= 1e-5 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        if ndc.z < 0.0 || ndc.z > 1.0 {
            return None;
        }
        let sx = (ndc.x * 0.5 + 0.5) * width;
        let sy = (0.5 - ndc.y * 0.5) * height;
        Some(Vec2::new(sx, sy))
    }

    /// Dynamic nice grid spacing (0.01, 0.05, 0.1, 0.25, 0.5, 1.0, 5.0, ...) based on camera distance.
    pub fn adaptive_grid_spacing(&self) -> f32 {
        let target = (self.distance * 0.045).max(0.001);
        let exp = target.log10().floor();
        let base = 10.0_f32.powf(exp);
        let frac = target / base;
        let nice = if frac < 1.5 {
            1.0
        } else if frac < 3.5 {
            2.0
        } else if frac < 7.5 {
            5.0
        } else {
            10.0
        };
        nice * base
    }
}
