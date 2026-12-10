use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 4],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

impl Default for Vertex {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            normal: [0.0, 1.0, 0.0],
            tangent: [1.0, 0.0, 0.0, 1.0],
            uv: [0.0; 2],
            color: [1.0; 4],
        }
    }
}

#[derive(Copy, Clone, Debug, Serialize, Deserialize)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Default for Aabb {
    fn default() -> Self {
        Self::empty()
    }
}

impl Aabb {
    pub fn empty() -> Self {
        Self {
            min: Vec3::splat(f32::INFINITY),
            max: Vec3::splat(f32::NEG_INFINITY),
        }
    }

    pub fn from_min_max(min: Vec3, max: Vec3) -> Self {
        Self { min, max }
    }

    pub fn is_valid(&self) -> bool {
        self.min.x.is_finite()
            && self.min.y.is_finite()
            && self.min.z.is_finite()
            && self.max.x.is_finite()
            && self.max.y.is_finite()
            && self.max.z.is_finite()
            && self.min.x <= self.max.x
            && self.min.y <= self.max.y
            && self.min.z <= self.max.z
    }

    pub fn expand_point(&mut self, p: Vec3) {
        self.min = self.min.min(p);
        self.max = self.max.max(p);
    }

    pub fn union(&self, other: &Self) -> Self {
        if !self.is_valid() {
            return *other;
        }
        if !other.is_valid() {
            return *self;
        }
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    pub fn transform(&self, matrix: Mat4) -> Self {
        if !self.is_valid() {
            return Self::empty();
        }
        let corners = [
            Vec3::new(self.min.x, self.min.y, self.min.z),
            Vec3::new(self.max.x, self.min.y, self.min.z),
            Vec3::new(self.min.x, self.max.y, self.min.z),
            Vec3::new(self.max.x, self.max.y, self.min.z),
            Vec3::new(self.min.x, self.min.y, self.max.z),
            Vec3::new(self.max.x, self.min.y, self.max.z),
            Vec3::new(self.min.x, self.max.y, self.max.z),
            Vec3::new(self.max.x, self.max.y, self.max.z),
        ];
        let mut out = Self::empty();
        for c in corners {
            out.expand_point(matrix.transform_point3(c));
        }
        out
    }

    pub fn center(&self) -> Vec3 {
        if !self.is_valid() {
            return Vec3::ZERO;
        }
        (self.min + self.max) * 0.5
    }

    pub fn size(&self) -> Vec3 {
        if !self.is_valid() {
            return Vec3::ZERO;
        }
        (self.max - self.min).max(Vec3::ZERO)
    }

    pub fn radius(&self) -> f32 {
        self.size().length() * 0.5
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AlphaMode {
    Opaque,
    Mask(f32),
    Blend,
}

#[derive(Clone, Debug)]
pub struct TextureData {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub is_srgb: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MaterialData {
    pub name: String,
    pub base_color_factor: [f32; 4],
    pub metallic_factor: f32,
    pub roughness_factor: f32,
    pub emissive_factor: [f32; 3],
    pub normal_scale: f32,
    pub occlusion_strength: f32,
    pub alpha_mode: AlphaMode,
    pub double_sided: bool,
    pub unlit: bool,
    pub base_color_texture: Option<usize>,
    pub metallic_roughness_texture: Option<usize>,
    pub normal_texture: Option<usize>,
    pub occlusion_texture: Option<usize>,
    pub emissive_texture: Option<usize>,
}

impl Default for MaterialData {
    fn default() -> Self {
        Self {
            name: "Default Material".to_string(),
            base_color_factor: [0.78, 0.81, 0.85, 1.0],
            metallic_factor: 0.15,
            roughness_factor: 0.42,
            emissive_factor: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Opaque,
            double_sided: false,
            unlit: false,
            base_color_texture: None,
            metallic_roughness_texture: None,
            normal_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PrimitiveData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub material_index: Option<usize>,
    pub bounds: Aabb,
}

#[derive(Clone, Debug)]
pub struct MeshData {
    pub name: String,
    pub primitives: Vec<PrimitiveData>,
    pub bounds: Aabb,
    pub vertex_count: usize,
    pub triangle_count: usize,
}

impl MeshData {
    pub fn from_primitives(name: impl Into<String>, primitives: Vec<PrimitiveData>) -> Self {
        let mut bounds = Aabb::empty();
        let mut vertex_count = 0;
        let mut triangle_count = 0;
        for p in &primitives {
            bounds = bounds.union(&p.bounds);
            vertex_count += p.vertices.len();
            triangle_count += p.indices.len() / 3;
        }
        Self {
            name: name.into(),
            primitives,
            bounds,
            vertex_count,
            triangle_count,
        }
    }
}

#[derive(Copy, Clone, Debug, Serialize, Deserialize)]
pub struct NodeTransform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for NodeTransform {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

impl NodeTransform {
    pub fn to_mat4(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }

    pub fn from_mat4(m: Mat4) -> Self {
        let (scale, rotation, translation) = m.to_scale_rotation_translation();
        Self {
            translation,
            rotation: rotation.normalize(),
            scale,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SceneNode {
    pub id: usize,
    pub name: String,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub mesh_index: Option<usize>,
    pub local_transform: NodeTransform,
    pub visible: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnimationInterpolation {
    Step,
    Linear,
    CubicSpline,
}

#[derive(Clone, Debug)]
pub enum AnimationOutputs {
    Translations(Vec<Vec3>),
    Rotations(Vec<Quat>),
    Scales(Vec<Vec3>),
}

#[derive(Clone, Debug)]
pub struct AnimationChannel {
    pub target_node: usize,
    pub timestamps: Vec<f32>,
    pub outputs: AnimationOutputs,
    pub interpolation: AnimationInterpolation,
}

#[derive(Clone, Debug)]
pub struct AnimationClip {
    pub name: String,
    pub duration: f32,
    pub channels: Vec<AnimationChannel>,
}

#[derive(Clone, Debug)]
pub struct HdrImage {
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// Linear RGBA f32 pixels (width * height)
    pub pixels: Vec<[f32; 4]>,
}

#[derive(Clone, Debug)]
pub struct SceneData {
    pub name: String,
    pub source_path: Option<PathBuf>,
    pub meshes: Vec<MeshData>,
    pub materials: Vec<MaterialData>,
    pub textures: Vec<TextureData>,
    pub nodes: Vec<SceneNode>,
    pub root_nodes: Vec<usize>,
    pub animations: Vec<AnimationClip>,
    pub bounds: Aabb,
    pub total_vertices: usize,
    pub total_triangles: usize,
}

impl SceneData {
    pub fn empty_scene() -> Self {
        Self {
            name: "Empty Scene".to_string(),
            source_path: None,
            meshes: Vec::new(),
            materials: Vec::new(),
            textures: Vec::new(),
            nodes: Vec::new(),
            root_nodes: Vec::new(),
            animations: Vec::new(),
            bounds: Aabb::from_min_max(Vec3::new(-0.5, 0.0, -0.5), Vec3::new(0.5, 1.0, 0.5)),
            total_vertices: 0,
            total_triangles: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.meshes.is_empty()
    }

    pub fn compute_world_transforms(&self, overrides: Option<&[NodeTransform]>) -> Vec<Mat4> {
        let mut world = vec![Mat4::IDENTITY; self.nodes.len()];
        fn recurse(
            node_id: usize,
            parent_mat: Mat4,
            nodes: &[SceneNode],
            overrides: Option<&[NodeTransform]>,
            world: &mut [Mat4],
        ) {
            if node_id >= nodes.len() {
                return;
            }
            let local = overrides
                .and_then(|o| o.get(node_id))
                .copied()
                .unwrap_or(nodes[node_id].local_transform)
                .to_mat4();
            let current = parent_mat * local;
            world[node_id] = current;
            for &child in &nodes[node_id].children {
                recurse(child, current, nodes, overrides, world);
            }
        }
        for &root in &self.root_nodes {
            recurse(root, Mat4::IDENTITY, &self.nodes, overrides, &mut world);
        }
        world
    }

    pub fn recompute_bounds_and_stats(&mut self) {
        let world = self.compute_world_transforms(None);
        let mut scene_bounds = Aabb::empty();
        let mut total_vertices = 0usize;
        let mut total_triangles = 0usize;

        for (idx, node) in self.nodes.iter().enumerate() {
            if let Some(mesh_idx) = node.mesh_index {
                if let Some(mesh) = self.meshes.get(mesh_idx) {
                    let transformed = mesh.bounds.transform(world[idx]);
                    scene_bounds = scene_bounds.union(&transformed);
                    total_vertices += mesh.vertex_count;
                    total_triangles += mesh.triangle_count;
                }
            }
        }

        if !scene_bounds.is_valid() {
            scene_bounds = Aabb::from_min_max(Vec3::splat(-0.5), Vec3::splat(0.5));
        }

        self.bounds = scene_bounds;
        self.total_vertices = total_vertices;
        self.total_triangles = total_triangles;
    }
}
