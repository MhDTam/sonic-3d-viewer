use crate::geometry::{compute_aabb, compute_smooth_normals, drop_invalid_triangles};
use crate::types::{
    MaterialData, MeshData, NodeTransform, PrimitiveData, SceneData, SceneNode, Vertex,
};
use crate::LoaderError;
use ply_rs::parser::Parser;
use ply_rs::ply::{DefaultElement, Property};
use std::fs::File;
use std::io::{BufRead, BufReader, Cursor};
use std::path::Path;

pub fn load_ply_from_path(path: &Path) -> Result<SceneData, LoaderError> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("PLY Model")
        .to_string();
    let mut scene = load_ply_from_reader(name, &mut reader)?;
    scene.source_path = Some(path.to_path_buf());
    Ok(scene)
}

pub fn load_ply_from_bytes(name: &str, bytes: &[u8]) -> Result<SceneData, LoaderError> {
    let mut cursor = Cursor::new(bytes);
    load_ply_from_reader(name.to_string(), &mut cursor)
}

fn prop_as_f32(el: &DefaultElement, key: &str) -> Option<f32> {
    match el.get(key)? {
        Property::Float(v) => Some(*v),
        Property::Double(v) => Some(*v as f32),
        Property::UChar(v) => Some(*v as f32 / 255.0),
        Property::Char(v) => Some(*v as f32),
        Property::Short(v) => Some(*v as f32),
        Property::UShort(v) => Some(*v as f32),
        Property::Int(v) => Some(*v as f32),
        Property::UInt(v) => Some(*v as f32),
        _ => None,
    }
}

fn load_ply_from_reader<R: BufRead>(
    name: String,
    reader: &mut R,
) -> Result<SceneData, LoaderError> {
    let parser = Parser::<DefaultElement>::new();
    let ply = parser
        .read_ply(reader)
        .map_err(|e| LoaderError::Ply(e.to_string()))?;

    let raw_vertices = ply
        .payload
        .get("vertex")
        .ok_or_else(|| LoaderError::Ply("PLY missing 'vertex' element".into()))?;

    let mut has_normals = false;
    let mut vertices = Vec::with_capacity(raw_vertices.len());

    for el in raw_vertices {
        let x = prop_as_f32(el, "x").unwrap_or(0.0);
        let y = prop_as_f32(el, "y").unwrap_or(0.0);
        let z = prop_as_f32(el, "z").unwrap_or(0.0);

        let nx = prop_as_f32(el, "nx");
        let ny = prop_as_f32(el, "ny");
        let nz = prop_as_f32(el, "nz");
        let normal = if let (Some(nx), Some(ny), Some(nz)) = (nx, ny, nz) {
            has_normals = true;
            [nx, ny, nz]
        } else {
            [0.0, 1.0, 0.0]
        };

        let r = prop_as_f32(el, "red").or_else(|| prop_as_f32(el, "r")).unwrap_or(1.0);
        let g = prop_as_f32(el, "green").or_else(|| prop_as_f32(el, "g")).unwrap_or(1.0);
        let b = prop_as_f32(el, "blue").or_else(|| prop_as_f32(el, "b")).unwrap_or(1.0);
        let a = prop_as_f32(el, "alpha").or_else(|| prop_as_f32(el, "a")).unwrap_or(1.0);

        vertices.push(Vertex {
            position: [x, y, z],
            normal,
            tangent: [1.0, 0.0, 0.0, 1.0],
            uv: [
                prop_as_f32(el, "u").or_else(|| prop_as_f32(el, "s")).unwrap_or(0.0),
                prop_as_f32(el, "v").or_else(|| prop_as_f32(el, "t")).unwrap_or(0.0),
            ],
            color: [r, g, b, a],
        });
    }

    let mut indices = Vec::new();
    if let Some(raw_faces) = ply.payload.get("face") {
        for el in raw_faces {
            let list = el
                .get("vertex_indices")
                .or_else(|| el.get("vertex_index"));
            let face_verts: Vec<u32> = match list {
                Some(Property::ListInt(v)) => v.iter().map(|&x| x as u32).collect(),
                Some(Property::ListUInt(v)) => v.clone(),
                Some(Property::ListShort(v)) => v.iter().map(|&x| x as u32).collect(),
                Some(Property::ListUShort(v)) => v.iter().map(|&x| x as u32).collect(),
                Some(Property::ListUChar(v)) => v.iter().map(|&x| x as u32).collect(),
                _ => continue,
            };
            if face_verts.len() >= 3 {
                for i in 1..(face_verts.len() - 1) {
                    indices.push(face_verts[0]);
                    indices.push(face_verts[i]);
                    indices.push(face_verts[i + 1]);
                }
            }
        }
    }

    // A negative `int` index wraps to a huge `u32` above, so this also drops those faces.
    drop_invalid_triangles(&mut indices, vertices.len());

    if indices.is_empty() {
        return Err(LoaderError::Ply("PLY file has no triangle faces".into()));
    }

    if !has_normals {
        compute_smooth_normals(&mut vertices, &indices);
    }
    let bounds = compute_aabb(&vertices);

    let material = MaterialData {
        name: "PLY Surface".to_string(),
        base_color_factor: [1.0, 1.0, 1.0, 1.0],
        metallic_factor: 0.08,
        roughness_factor: 0.45,
        ..Default::default()
    };

    let prim = PrimitiveData {
        vertices,
        indices,
        material_index: Some(0),
        bounds,
    };
    let mesh = MeshData::from_primitives(name.clone(), vec![prim]);
    let node = SceneNode {
        id: 0,
        name: name.clone(),
        parent: None,
        children: Vec::new(),
        mesh_index: Some(0),
        local_transform: NodeTransform::default(),
        visible: true,
    };

    let mut scene = SceneData {
        name,
        source_path: None,
        meshes: vec![mesh],
        materials: vec![material],
        textures: Vec::new(),
        nodes: vec![node],
        root_nodes: vec![0],
        animations: Vec::new(),
        bounds: Default::default(),
        total_vertices: 0,
        total_triangles: 0,
    };
    scene.recompute_bounds_and_stats();
    Ok(scene)
}
