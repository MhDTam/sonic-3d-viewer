use glam::{Mat4, Vec3};
use sonic_loaders::{Aabb, SceneData};

#[derive(Copy, Clone, Debug)]
pub struct PickHit {
    pub node_id: usize,
    pub distance: f32,
    pub world_point: Vec3,
}

pub fn pick_node(
    scene: &SceneData,
    world_transforms: &[Mat4],
    effective_visibility: &[bool],
    ray_origin: Vec3,
    ray_dir: Vec3,
) -> Option<PickHit> {
    let mut best: Option<PickHit> = None;

    for (node_id, node) in scene.nodes.iter().enumerate() {
        if !effective_visibility.get(node_id).copied().unwrap_or(true) {
            continue;
        }
        let Some(mesh_idx) = node.mesh_index else {
            continue;
        };
        let Some(mesh) = scene.meshes.get(mesh_idx) else {
            continue;
        };
        let world = world_transforms.get(node_id).copied().unwrap_or(Mat4::IDENTITY);
        let world_aabb = mesh.bounds.transform(world);
        let max_t = best.map(|h| h.distance).unwrap_or(f32::INFINITY);
        if ray_aabb_hit(ray_origin, ray_dir, world_aabb, max_t).is_none() {
            continue;
        }

        let inv_world = world.inverse();
        let local_origin = inv_world.transform_point3(ray_origin);
        let local_dir = inv_world.transform_vector3(ray_dir).normalize_or_zero();
        if local_dir.length_squared() < 1e-8 {
            continue;
        }

        for prim in &mesh.primitives {
            if ray_aabb_hit(local_origin, local_dir, prim.bounds, f32::INFINITY).is_none() {
                continue;
            }
            for tri in prim.indices.as_chunks::<3>().0 {
                let p0 = Vec3::from_array(prim.vertices[tri[0] as usize].position);
                let p1 = Vec3::from_array(prim.vertices[tri[1] as usize].position);
                let p2 = Vec3::from_array(prim.vertices[tri[2] as usize].position);
                if let Some(t_local) = ray_triangle_hit(local_origin, local_dir, p0, p1, p2) {
                    let local_hit = local_origin + local_dir * t_local;
                    let world_hit = world.transform_point3(local_hit);
                    let dist = (world_hit - ray_origin).dot(ray_dir);
                    if dist > 0.0 && dist < best.map(|h| h.distance).unwrap_or(f32::INFINITY) {
                        best = Some(PickHit {
                            node_id,
                            distance: dist,
                            world_point: world_hit,
                        });
                    }
                }
            }
        }
    }

    best
}

fn ray_aabb_hit(origin: Vec3, dir: Vec3, aabb: Aabb, max_t: f32) -> Option<f32> {
    if !aabb.is_valid() {
        return None;
    }
    let mut tmin = 0.0f32;
    let mut tmax = max_t;
    for axis in 0..3 {
        let d = dir[axis];
        if d.abs() < 1e-8 {
            if origin[axis] < aabb.min[axis] || origin[axis] > aabb.max[axis] {
                return None;
            }
        } else {
            let inv_d = 1.0 / d;
            let mut t1 = (aabb.min[axis] - origin[axis]) * inv_d;
            let mut t2 = (aabb.max[axis] - origin[axis]) * inv_d;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}

fn ray_triangle_hit(origin: Vec3, dir: Vec3, v0: Vec3, v1: Vec3, v2: Vec3) -> Option<f32> {
    let eps = 1e-7;
    let e1 = v1 - v0;
    let e2 = v2 - v0;
    let h = dir.cross(e2);
    let a = e1.dot(h);
    if a.abs() < eps {
        return None;
    }
    let f = 1.0 / a;
    let s = origin - v0;
    let u = f * s.dot(h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = f * dir.dot(q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = f * e2.dot(q);
    if t > eps {
        Some(t)
    } else {
        None
    }
}
