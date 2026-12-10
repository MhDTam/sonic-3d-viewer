use glam::{Quat, Vec3};
use sonic_loaders::{
    AnimationChannel, AnimationClip, AnimationInterpolation, AnimationOutputs, NodeTransform,
    SceneData,
};

#[derive(Clone, Debug)]
pub struct AnimationPlayer {
    pub active_clip: usize,
    pub time: f32,
    pub playing: bool,
    pub looping: bool,
    pub speed: f32,
}

impl Default for AnimationPlayer {
    fn default() -> Self {
        Self {
            active_clip: 0,
            time: 0.0,
            playing: false,
            looping: true,
            speed: 1.0,
        }
    }
}

impl AnimationPlayer {
    pub fn reset_for_scene(&mut self, scene: &SceneData) {
        self.active_clip = 0;
        self.time = 0.0;
        // Start playing automatically for imported animated glTF models, paused for demo scene
        self.playing = !scene.animations.is_empty() && scene.source_path.is_some();
        self.looping = true;
        self.speed = 1.0;
    }

    pub fn active_clip<'a>(&self, scene: &'a SceneData) -> Option<&'a AnimationClip> {
        scene.animations.get(self.active_clip)
    }

    pub fn advance(&mut self, scene: &SceneData, dt: f32) -> bool {
        if !self.playing {
            return false;
        }
        let Some(clip) = scene.animations.get(self.active_clip) else {
            return false;
        };
        let duration = clip.duration.max(0.001);
        self.time += dt * self.speed;
        if self.time > duration {
            if self.looping {
                self.time %= duration;
            } else {
                self.time = duration;
                self.playing = false;
            }
        } else if self.time < 0.0 {
            self.time = 0.0;
        }
        true
    }

    pub fn evaluate(&self, scene: &SceneData) -> Option<Vec<NodeTransform>> {
        let clip = scene.animations.get(self.active_clip)?;
        let mut transforms: Vec<NodeTransform> =
            scene.nodes.iter().map(|n| n.local_transform).collect();

        for ch in &clip.channels {
            if ch.target_node >= transforms.len() || ch.timestamps.is_empty() {
                continue;
            }
            sample_channel(ch, self.time, &mut transforms[ch.target_node]);
        }
        Some(transforms)
    }
}

fn find_keyframe(timestamps: &[f32], t: f32) -> (usize, usize, f32) {
    if timestamps.len() <= 1 || t <= timestamps[0] {
        return (0, 0, 0.0);
    }
    let last = timestamps.len() - 1;
    if t >= timestamps[last] {
        return (last, last, 0.0);
    }
    let idx = timestamps.partition_point(|&ts| ts <= t).saturating_sub(1);
    let next = (idx + 1).min(last);
    let span = (timestamps[next] - timestamps[idx]).max(1e-6);
    let frac = ((t - timestamps[idx]) / span).clamp(0.0, 1.0);
    (idx, next, frac)
}

fn sample_channel(ch: &AnimationChannel, t: f32, out: &mut NodeTransform) {
    let (i0, i1, frac) = find_keyframe(&ch.timestamps, t);
    let dt = (ch.timestamps[i1] - ch.timestamps[i0]).max(1e-6);

    match &ch.outputs {
        AnimationOutputs::Translations(vals) => {
            if vals.is_empty() {
                return;
            }
            out.translation = sample_vec3(vals, i0, i1, frac, dt, ch.interpolation);
        }
        AnimationOutputs::Scales(vals) => {
            if vals.is_empty() {
                return;
            }
            out.scale = sample_vec3(vals, i0, i1, frac, dt, ch.interpolation);
        }
        AnimationOutputs::Rotations(vals) => {
            if vals.is_empty() {
                return;
            }
            out.rotation = sample_quat(vals, i0, i1, frac, dt, ch.interpolation);
        }
    }
}

fn sample_vec3(
    vals: &[Vec3],
    i0: usize,
    i1: usize,
    s: f32,
    dt: f32,
    interp: AnimationInterpolation,
) -> Vec3 {
    match interp {
        AnimationInterpolation::Step => vals[i0.min(vals.len() - 1)],
        AnimationInterpolation::Linear => {
            let a = vals[i0.min(vals.len() - 1)];
            let b = vals[i1.min(vals.len() - 1)];
            a.lerp(b, s)
        }
        AnimationInterpolation::CubicSpline => {
            let v0 = vals.get(i0 * 3 + 1).copied().unwrap_or(Vec3::ZERO);
            let b0 = vals.get(i0 * 3 + 2).copied().unwrap_or(Vec3::ZERO);
            let a1 = vals.get(i1 * 3).copied().unwrap_or(Vec3::ZERO);
            let v1 = vals.get(i1 * 3 + 1).copied().unwrap_or(v0);
            let s2 = s * s;
            let s3 = s2 * s;
            (2.0 * s3 - 3.0 * s2 + 1.0) * v0
                + (s3 - 2.0 * s2 + s) * dt * b0
                + (-2.0 * s3 + 3.0 * s2) * v1
                + (s3 - s2) * dt * a1
        }
    }
}

fn sample_quat(
    vals: &[Quat],
    i0: usize,
    i1: usize,
    s: f32,
    dt: f32,
    interp: AnimationInterpolation,
) -> Quat {
    match interp {
        AnimationInterpolation::Step => vals[i0.min(vals.len() - 1)].normalize(),
        AnimationInterpolation::Linear => {
            let a = vals[i0.min(vals.len() - 1)].normalize();
            let b = vals[i1.min(vals.len() - 1)].normalize();
            a.slerp(b, s).normalize()
        }
        AnimationInterpolation::CubicSpline => {
            let v0 = vals.get(i0 * 3 + 1).copied().unwrap_or(Quat::IDENTITY);
            let b0 = vals.get(i0 * 3 + 2).copied().unwrap_or(Quat::IDENTITY);
            let a1 = vals.get(i1 * 3).copied().unwrap_or(Quat::IDENTITY);
            let v1 = vals.get(i1 * 3 + 1).copied().unwrap_or(v0);
            let s2 = s * s;
            let s3 = s2 * s;
            let h00 = 2.0 * s3 - 3.0 * s2 + 1.0;
            let h10 = (s3 - 2.0 * s2 + s) * dt;
            let h01 = -2.0 * s3 + 3.0 * s2;
            let h11 = (s3 - s2) * dt;
            Quat::from_xyzw(
                h00 * v0.x + h10 * b0.x + h01 * v1.x + h11 * a1.x,
                h00 * v0.y + h10 * b0.y + h01 * v1.y + h11 * a1.y,
                h00 * v0.z + h10 * b0.z + h01 * v1.z + h11 * a1.z,
                h00 * v0.w + h10 * b0.w + h01 * v1.w + h11 * a1.w,
            )
            .normalize()
        }
    }
}
