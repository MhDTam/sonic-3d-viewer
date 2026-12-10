use glam::{Mat4, Quat, Vec3};
use sonic_loaders::geometry::{compute_aabb, generate_tangents};
use sonic_loaders::{
    AnimationChannel, AnimationClip, AnimationInterpolation, AnimationOutputs, MaterialData,
    MeshData, NodeTransform, PrimitiveData, SceneData, SceneNode, Vertex,
};
use std::f32::consts::TAU;

struct MeshBuilder {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

impl MeshBuilder {
    fn new() -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
        }
    }

    fn push_box(&mut self, center: Vec3, half: Vec3, rot: Quat) {
        let faces: [(Vec3, Vec3, Vec3); 6] = [
            (Vec3::X, Vec3::Y, Vec3::Z),
            (-Vec3::X, Vec3::Y, -Vec3::Z),
            (Vec3::Y, -Vec3::Z, Vec3::X),
            (-Vec3::Y, Vec3::Z, Vec3::X),
            (Vec3::Z, Vec3::Y, -Vec3::X),
            (-Vec3::Z, Vec3::Y, Vec3::X),
        ];
        for (n, up, right) in faces {
            let base = self.vertices.len() as u32;
            let wn = (rot * n).normalize();
            let corners = [
                (-1.0, -1.0, 0.0, 1.0),
                (1.0, -1.0, 1.0, 1.0),
                (1.0, 1.0, 1.0, 0.0),
                (-1.0, 1.0, 0.0, 0.0),
            ];
            for (u, v, tu, tv) in corners {
                let local = (n + right * u + up * v) * half;
                let pos = center + rot * local;
                self.vertices.push(Vertex {
                    position: pos.to_array(),
                    normal: wn.to_array(),
                    tangent: [1.0, 0.0, 0.0, 1.0],
                    uv: [tu, tv],
                    color: [1.0; 4],
                });
            }
            self.indices
                .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }

    fn push_cylinder(&mut self, center: Vec3, radius_top: f32, radius_bot: f32, height: f32, segs: u32, rot: Quat) {
        let half_h = height * 0.5;
        let base_side = self.vertices.len() as u32;

        // Side wall
        for i in 0..=segs {
            let t = i as f32 / segs as f32;
            let angle = t * TAU;
            let (s, c) = angle.sin_cos();
            let slope = (radius_bot - radius_top) / height.max(1e-4);
            let local_n = Vec3::new(c, slope, s).normalize();
            let wn = (rot * local_n).normalize();

            let p_bot = center + rot * Vec3::new(c * radius_bot, -half_h, s * radius_bot);
            let p_top = center + rot * Vec3::new(c * radius_top, half_h, s * radius_top);

            self.vertices.push(Vertex {
                position: p_bot.to_array(),
                normal: wn.to_array(),
                tangent: [1.0, 0.0, 0.0, 1.0],
                uv: [t, 1.0],
                color: [1.0; 4],
            });
            self.vertices.push(Vertex {
                position: p_top.to_array(),
                normal: wn.to_array(),
                tangent: [1.0, 0.0, 0.0, 1.0],
                uv: [t, 0.0],
                color: [1.0; 4],
            });
        }
        for i in 0..segs {
            let a = base_side + i * 2;
            let b = a + 1;
            let c = a + 2;
            let d = a + 3;
            self.indices.extend_from_slice(&[a, c, b, b, c, d]);
        }

        // Top & bottom caps
        for (y, r, n_dir, flip) in [
            (half_h, radius_top, Vec3::Y, false),
            (-half_h, radius_bot, -Vec3::Y, true),
        ] {
            if r <= 1e-5 {
                continue;
            }
            let wn = (rot * n_dir).normalize();
            let center_idx = self.vertices.len() as u32;
            self.vertices.push(Vertex {
                position: (center + rot * Vec3::new(0.0, y, 0.0)).to_array(),
                normal: wn.to_array(),
                tangent: [1.0, 0.0, 0.0, 1.0],
                uv: [0.5, 0.5],
                color: [1.0; 4],
            });
            let ring_start = self.vertices.len() as u32;
            for i in 0..=segs {
                let angle = (i as f32 / segs as f32) * TAU;
                let (s, c) = angle.sin_cos();
                let pos = center + rot * Vec3::new(c * r, y, s * r);
                self.vertices.push(Vertex {
                    position: pos.to_array(),
                    normal: wn.to_array(),
                    tangent: [1.0, 0.0, 0.0, 1.0],
                    uv: [0.5 + 0.5 * c, 0.5 + 0.5 * s],
                    color: [1.0; 4],
                });
            }
            for i in 0..segs {
                let i0 = ring_start + i;
                let i1 = ring_start + i + 1;
                if flip {
                    self.indices.extend_from_slice(&[center_idx, i0, i1]);
                } else {
                    self.indices.extend_from_slice(&[center_idx, i1, i0]);
                }
            }
        }
    }

    fn finish(mut self, material_index: usize) -> PrimitiveData {
        generate_tangents(&mut self.vertices, &self.indices);
        let bounds = compute_aabb(&self.vertices);
        PrimitiveData {
            vertices: self.vertices,
            indices: self.indices,
            material_index: Some(material_index),
            bounds,
        }
    }
}

/// Generates a precision multi-part Articulated Robotic Arm assembly for instant out-of-the-box inspection.
pub fn create_demo_robotic_arm_scene() -> SceneData {
    let materials = vec![
        MaterialData {
            name: "Machined_Aluminum".into(),
            base_color_factor: [0.80, 0.84, 0.88, 1.0],
            metallic_factor: 0.72,
            roughness_factor: 0.28,
            ..Default::default()
        },
        MaterialData {
            name: "Anodized_Slate".into(),
            base_color_factor: [0.27, 0.32, 0.39, 1.0],
            metallic_factor: 0.55,
            roughness_factor: 0.36,
            ..Default::default()
        },
        MaterialData {
            name: "Ceramic_White_Housing".into(),
            base_color_factor: [0.88, 0.91, 0.95, 1.0],
            metallic_factor: 0.12,
            roughness_factor: 0.34,
            ..Default::default()
        },
        MaterialData {
            name: "Sonic_Cobalt_Accent".into(),
            base_color_factor: [0.16, 0.42, 0.88, 1.0],
            metallic_factor: 0.65,
            roughness_factor: 0.26,
            ..Default::default()
        },
        MaterialData {
            name: "Chrome_Piston".into(),
            base_color_factor: [0.92, 0.94, 0.97, 1.0],
            metallic_factor: 0.96,
            roughness_factor: 0.12,
            ..Default::default()
        },
    ];

    let rot_z90 = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let rot_x90 = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);

    // Mesh 0: Base_Platform_01
    let mesh_base = {
        let mut b0 = MeshBuilder::new();
        b0.push_cylinder(Vec3::new(0.0, 0.035, 0.0), 0.34, 0.37, 0.07, 40, Quat::IDENTITY);
        b0.push_cylinder(Vec3::new(0.0, 0.11, 0.0), 0.25, 0.29, 0.10, 36, Quat::IDENTITY);
        let mut b1 = MeshBuilder::new();
        // 8 mounting bolts around base flange
        for i in 0..8 {
            let a = (i as f32 / 8.0) * TAU;
            b1.push_cylinder(
                Vec3::new(a.cos() * 0.31, 0.078, a.sin() * 0.31),
                0.018,
                0.018,
                0.024,
                10,
                Quat::IDENTITY,
            );
        }
        b1.push_cylinder(Vec3::new(0.0, 0.175, 0.0), 0.265, 0.265, 0.032, 36, Quat::IDENTITY);
        MeshData::from_primitives("Base_Platform_01", vec![b0.finish(2), b1.finish(1)])
    };

    // Mesh 1: Lower_Articulated_Joint
    let mesh_turret = {
        let mut housing = MeshBuilder::new();
        housing.push_cylinder(Vec3::new(0.0, 0.09, 0.0), 0.22, 0.23, 0.18, 32, Quat::IDENTITY);
        housing.push_box(Vec3::new(-0.08, 0.14, 0.0), Vec3::new(0.14, 0.12, 0.15), Quat::IDENTITY);
        // Side yoke arms
        housing.push_box(Vec3::new(0.0, 0.25, 0.135), Vec3::new(0.11, 0.11, 0.032), Quat::IDENTITY);
        housing.push_box(Vec3::new(0.0, 0.25, -0.135), Vec3::new(0.11, 0.11, 0.032), Quat::IDENTITY);

        let mut drum = MeshBuilder::new();
        drum.push_cylinder(Vec3::new(0.0, 0.26, 0.0), 0.13, 0.13, 0.34, 32, rot_x90);
        MeshData::from_primitives("Lower_Articulated_Joint", vec![housing.finish(2), drum.finish(1)])
    };

    // Mesh 2: Servo_Actuator_Main
    let mesh_servo = {
        let mut body = MeshBuilder::new();
        body.push_cylinder(Vec3::new(0.0, 0.0, 0.19), 0.125, 0.125, 0.14, 32, rot_x90);
        body.push_cylinder(Vec3::new(0.0, 0.0, 0.275), 0.095, 0.115, 0.04, 32, rot_x90);
        // Cooling ribs
        let mut ribs = MeshBuilder::new();
        for i in 0..4 {
            let z = 0.14 + i as f32 * 0.028;
            ribs.push_cylinder(Vec3::new(0.0, 0.0, z), 0.134, 0.134, 0.012, 32, rot_x90);
        }
        // Back counterbalance motor
        body.push_cylinder(Vec3::new(-0.18, -0.02, 0.0), 0.085, 0.085, 0.18, 28, rot_z90);
        MeshData::from_primitives("Servo_Actuator_Main", vec![body.finish(3), ribs.finish(0)])
    };

    // Mesh 3: Hydraulic_Cylinder_L
    let mesh_hydraulic = {
        let mut sleeve = MeshBuilder::new();
        sleeve.push_cylinder(Vec3::new(-0.11, 0.15, -0.11), 0.036, 0.036, 0.28, 20, Quat::from_rotation_z(0.28));
        let mut rod = MeshBuilder::new();
        rod.push_cylinder(Vec3::new(-0.16, 0.34, -0.11), 0.020, 0.020, 0.26, 18, Quat::from_rotation_z(0.28));
        MeshData::from_primitives("Hydraulic_Cylinder_L", vec![sleeve.finish(1), rod.finish(4)])
    };

    // Mesh 4: Arm_Structural_Strut
    let mesh_boom = {
        let tilt = Quat::from_rotation_z(0.38);
        let mut boom = MeshBuilder::new();
        boom.push_box(Vec3::new(-0.11, 0.29, 0.0), Vec3::new(0.082, 0.31, 0.095), tilt);
        // Side reinforcement plates
        let mut trim = MeshBuilder::new();
        trim.push_box(Vec3::new(-0.11, 0.29, 0.102), Vec3::new(0.045, 0.25, 0.012), tilt);
        trim.push_box(Vec3::new(-0.11, 0.29, -0.102), Vec3::new(0.045, 0.25, 0.012), tilt);
        // Elbow joint hub
        trim.push_cylinder(Vec3::new(-0.22, 0.56, 0.0), 0.115, 0.115, 0.24, 32, rot_x90);
        MeshData::from_primitives("Arm_Structural_Strut", vec![boom.finish(2), trim.finish(0)])
    };

    // Mesh 5: Forearm_Housing
    let mesh_forearm = {
        let mut arm = MeshBuilder::new();
        arm.push_box(Vec3::new(0.24, 0.02, 0.0), Vec3::new(0.26, 0.072, 0.076), Quat::IDENTITY);
        arm.push_cylinder(Vec3::new(0.49, 0.02, 0.0), 0.074, 0.078, 0.14, 28, rot_z90);
        // Rear elbow motor cap
        let mut cap = MeshBuilder::new();
        cap.push_cylinder(Vec3::new(-0.10, 0.02, 0.0), 0.082, 0.095, 0.14, 28, rot_z90);
        cap.push_cylinder(Vec3::new(0.0, 0.02, 0.135), 0.068, 0.068, 0.06, 24, rot_x90);
        MeshData::from_primitives("Forearm_Housing", vec![arm.finish(2), cap.finish(1)])
    };

    // Mesh 6: Rotational_Drive
    let mesh_wrist = {
        let mut drive = MeshBuilder::new();
        drive.push_cylinder(Vec3::new(0.07, 0.0, 0.0), 0.068, 0.072, 0.11, 28, rot_z90);
        drive.push_box(Vec3::new(0.14, -0.05, 0.0), Vec3::new(0.055, 0.085, 0.065), Quat::IDENTITY);
        let mut collar = MeshBuilder::new();
        collar.push_cylinder(Vec3::new(0.14, -0.14, 0.0), 0.062, 0.058, 0.05, 24, Quat::IDENTITY);
        MeshData::from_primitives("Rotational_Drive", vec![drive.finish(0), collar.finish(3)])
    };

    // Mesh 7: Gripper_Assembly
    let mesh_gripper = {
        let mut base = MeshBuilder::new();
        base.push_box(Vec3::new(0.0, -0.02, 0.0), Vec3::new(0.068, 0.032, 0.095), Quat::IDENTITY);
        let mut fingers = MeshBuilder::new();
        // Left & right articulated fingers
        for sign in [-1.0_f32, 1.0_f32] {
            let splay = Quat::from_rotation_x(sign * 0.24);
            fingers.push_box(Vec3::new(0.0, -0.10, sign * 0.075), Vec3::new(0.026, 0.065, 0.016), splay);
            let tip_rot = Quat::from_rotation_x(-sign * 0.22);
            fingers.push_box(Vec3::new(0.0, -0.20, sign * 0.072), Vec3::new(0.022, 0.055, 0.014), tip_rot);
        }
        MeshData::from_primitives("Gripper_Assembly", vec![base.finish(1), fingers.finish(0)])
    };

    // Mesh 8: Sensor_Array
    let mesh_sensor = {
        let mut housing = MeshBuilder::new();
        housing.push_box(Vec3::new(0.065, 0.02, 0.0), Vec3::new(0.032, 0.024, 0.048), Quat::IDENTITY);
        let mut lens = MeshBuilder::new();
        lens.push_cylinder(Vec3::new(0.098, 0.02, -0.02), 0.013, 0.013, 0.014, 16, rot_z90);
        lens.push_cylinder(Vec3::new(0.098, 0.02, 0.02), 0.013, 0.013, 0.014, 16, rot_z90);
        MeshData::from_primitives("Sensor_Array", vec![housing.finish(1), lens.finish(3)])
    };

    let meshes = vec![
        mesh_base,
        mesh_turret,
        mesh_servo,
        mesh_hydraulic,
        mesh_boom,
        mesh_forearm,
        mesh_wrist,
        mesh_gripper,
        mesh_sensor,
    ];

    // Hierarchical Scene Graph rotated so the arm's front faces +Z (glTF 2.0 standard front!)
    let nodes = vec![
        SceneNode {
            id: 0,
            name: "Robotic_Arm_Assy".into(),
            parent: None,
            children: vec![1, 2],
            mesh_index: None,
            local_transform: NodeTransform {
                translation: Vec3::ZERO,
                rotation: Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2),
                scale: Vec3::ONE,
            },
            visible: true,
        },
        SceneNode {
            id: 1,
            name: "Base_Platform_01".into(),
            parent: Some(0),
            children: vec![],
            mesh_index: Some(0),
            local_transform: NodeTransform::default(),
            visible: true,
        },
        SceneNode {
            id: 2,
            name: "Lower_Articulated_Joint".into(),
            parent: Some(0),
            children: vec![3],
            mesh_index: Some(1),
            local_transform: NodeTransform {
                translation: Vec3::new(0.0, 0.19, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
            visible: true,
        },
        SceneNode {
            id: 3,
            name: "Upper_Arm_Sub_Assy".into(),
            parent: Some(2),
            children: vec![4, 5, 6, 7],
            mesh_index: None,
            local_transform: NodeTransform {
                translation: Vec3::new(0.0, 0.26, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
            visible: true,
        },
        SceneNode {
            id: 4,
            name: "Servo_Actuator_Main".into(),
            parent: Some(3),
            children: vec![],
            mesh_index: Some(2),
            local_transform: NodeTransform::default(),
            visible: true,
        },
        SceneNode {
            id: 5,
            name: "Hydraulic_Cylinder_L".into(),
            parent: Some(3),
            children: vec![],
            mesh_index: Some(3),
            local_transform: NodeTransform::default(),
            visible: true,
        },
        SceneNode {
            id: 6,
            name: "Arm_Structural_Strut".into(),
            parent: Some(3),
            children: vec![],
            mesh_index: Some(4),
            local_transform: NodeTransform::default(),
            visible: true,
        },
        SceneNode {
            id: 7,
            name: "Forearm_Housing".into(),
            parent: Some(3),
            children: vec![8],
            mesh_index: Some(5),
            local_transform: NodeTransform {
                translation: Vec3::new(-0.22, 0.56, 0.0),
                rotation: Quat::from_rotation_z(-0.08),
                scale: Vec3::ONE,
            },
            visible: true,
        },
        SceneNode {
            id: 8,
            name: "Wrist_End_Effector".into(),
            parent: Some(7),
            children: vec![9, 10, 11],
            mesh_index: None,
            local_transform: NodeTransform {
                translation: Vec3::new(0.54, 0.02, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
            visible: true,
        },
        SceneNode {
            id: 9,
            name: "Rotational_Drive".into(),
            parent: Some(8),
            children: vec![],
            mesh_index: Some(6),
            local_transform: NodeTransform::default(),
            visible: true,
        },
        SceneNode {
            id: 10,
            name: "Gripper_Assembly".into(),
            parent: Some(8),
            children: vec![],
            mesh_index: Some(7),
            local_transform: NodeTransform {
                translation: Vec3::new(0.14, -0.165, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
            visible: true,
        },
        SceneNode {
            id: 11,
            name: "Sensor_Array".into(),
            parent: Some(8),
            children: vec![],
            mesh_index: Some(8),
            local_transform: NodeTransform {
                translation: Vec3::new(0.11, -0.04, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
            visible: true,
        },
    ];

    // Smooth demo articulation clip (paused by default; press Space to preview!)
    let animations = vec![AnimationClip {
        name: "Articulation_Demo".into(),
        duration: 6.0,
        channels: vec![
            AnimationChannel {
                target_node: 2,
                timestamps: vec![0.0, 1.5, 3.0, 4.5, 6.0],
                outputs: AnimationOutputs::Rotations(vec![
                    Quat::IDENTITY,
                    Quat::from_rotation_y(0.45),
                    Quat::IDENTITY,
                    Quat::from_rotation_y(-0.45),
                    Quat::IDENTITY,
                ]),
                interpolation: AnimationInterpolation::Linear,
            },
            AnimationChannel {
                target_node: 3,
                timestamps: vec![0.0, 3.0, 6.0],
                outputs: AnimationOutputs::Rotations(vec![
                    Quat::IDENTITY,
                    Quat::from_rotation_z(-0.18),
                    Quat::IDENTITY,
                ]),
                interpolation: AnimationInterpolation::Linear,
            },
            AnimationChannel {
                target_node: 7,
                timestamps: vec![0.0, 3.0, 6.0],
                outputs: AnimationOutputs::Rotations(vec![
                    Quat::from_rotation_z(-0.08),
                    Quat::from_rotation_z(0.16),
                    Quat::from_rotation_z(-0.08),
                ]),
                interpolation: AnimationInterpolation::Linear,
            },
            AnimationChannel {
                target_node: 10,
                timestamps: vec![0.0, 1.5, 3.0, 4.5, 6.0],
                outputs: AnimationOutputs::Rotations(vec![
                    Quat::IDENTITY,
                    Quat::from_rotation_y(0.7),
                    Quat::IDENTITY,
                    Quat::from_rotation_y(-0.7),
                    Quat::IDENTITY,
                ]),
                interpolation: AnimationInterpolation::Linear,
            },
        ],
    }];

    // Suppress unused import warning on Mat4 if not directly used here
    let _ = Mat4::IDENTITY;

    let mut scene = SceneData {
        name: "Robotic_Arm_Assy (Demo)".into(),
        source_path: None,
        meshes,
        materials,
        textures: Vec::new(),
        nodes,
        root_nodes: vec![0],
        animations,
        bounds: Default::default(),
        total_vertices: 0,
        total_triangles: 0,
    };
    scene.recompute_bounds_and_stats();
    scene
}
