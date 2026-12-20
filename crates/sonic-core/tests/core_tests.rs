use glam::Vec3;
use sonic_core::{
    create_demo_robotic_arm_scene, picking::pick_node, AnimationPlayer, CameraPreset, OrbitCamera,
};
use sonic_loaders::{load_scene_from_bytes, Aabb};

#[test]
fn demo_robotic_arm_scene_is_valid_and_hierarchical() {
    let scene = create_demo_robotic_arm_scene();
    assert!(scene.bounds.is_valid());
    assert!(scene.total_vertices > 1000);
    assert!(scene.total_triangles > 1000);
    assert_eq!(scene.root_nodes, vec![0]);
    assert!(scene.nodes.len() >= 12);
    assert!(!scene.animations.is_empty());
}

#[test]
fn camera_framing_and_picking_hit_demo_model() {
    let scene = create_demo_robotic_arm_scene();
    let worlds = scene.compute_world_transforms(None);
    let vis = vec![true; scene.nodes.len()];

    let mut cam = OrbitCamera::default();
    cam.frame_aabb(scene.bounds, true);
    let (origin, dir) = cam.screen_ray(640.0, 360.0, 1280.0, 720.0);
    let hit = pick_node(&scene, &worlds, &vis, origin, dir);
    assert!(hit.is_some(), "Center ray should hit the framed robotic arm");

    cam.apply_preset(CameraPreset::Top);
    for _ in 0..80 {
        cam.update(0.016);
    }
    assert!(cam.eye_position().y > scene.bounds.max.y);

    // Verify all 4 cardinal presets sit on the exact expected world axes relative to target
    let center = cam.target;
    for (preset, expected_dir) in [
        (CameraPreset::Front, Vec3::Z),
        (CameraPreset::Back, -Vec3::Z),
        (CameraPreset::Right, Vec3::X),
        (CameraPreset::Left, -Vec3::X),
    ] {
        cam.apply_preset(preset);
        for _ in 0..100 {
            cam.update(0.016);
        }
        let dir = (cam.eye_position() - center).normalize();
        assert!(
            dir.dot(expected_dir) > 0.99,
            "Preset {preset:?} mismatch: got {dir:?}, expected {expected_dir:?}"
        );
    }

    // Verify horizontal WASD movement stays level (Y unchanged) and shifts XZ cleanly
    let target_before = cam.target_goal;
    cam.move_local(1.0, 0.0, 0.0, 0.1, false);
    assert!((cam.target_goal - target_before).length() > 0.01);
    assert!((cam.target_goal.y - target_before.y).abs() < 1e-5);
}

#[test]
fn animation_player_advances_and_loops() {
    let scene = create_demo_robotic_arm_scene();
    let mut anim = AnimationPlayer {
        playing: true,
        looping: true,
        ..Default::default()
    };
    assert!(anim.advance(&scene, 2.5));
    let overrides = anim.evaluate(&scene).expect("Demo has animation clip");
    assert_eq!(overrides.len(), scene.nodes.len());
}

#[test]
fn obj_and_stl_in_memory_loaders_work() {
    let obj_bytes = b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
    let obj_scene = load_scene_from_bytes("tri", "obj", obj_bytes).expect("OBJ should parse");
    assert_eq!(obj_scene.total_triangles, 1);
    assert!(obj_scene.bounds.is_valid());

    let stl_bytes = b"solid tri\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid tri\n";
    let stl_scene = load_scene_from_bytes("tri", "stl", stl_bytes).expect("STL should parse");
    assert_eq!(stl_scene.total_triangles, 1);
    // STL uses Z-up CAD coordinates; our loader rotates -90° around X so XY ground becomes XZ ground.
    assert_eq!(stl_scene.bounds.size(), Vec3::new(1.0, 0.0, 1.0));
}

#[test]
fn aabb_union_and_radius() {
    let a = Aabb::from_min_max(Vec3::ZERO, Vec3::ONE);
    let b = Aabb::from_min_max(Vec3::splat(-1.0), Vec3::ZERO);
    let u = a.union(&b);
    assert_eq!(u.min, Vec3::splat(-1.0));
    assert_eq!(u.max, Vec3::ONE);
    assert!((u.center() - Vec3::ZERO).length() < 1e-6);
}
