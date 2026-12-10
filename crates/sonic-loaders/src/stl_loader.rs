use crate::geometry::compute_aabb;
use crate::types::{
    MaterialData, MeshData, NodeTransform, PrimitiveData, SceneData, SceneNode, Vertex,
};
use crate::LoaderError;
use glam::Vec3;
use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::Path;

pub fn load_stl_from_path(path: &Path) -> Result<SceneData, LoaderError> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("STL Model")
        .to_string();
    let mut scene = load_stl_from_reader(name, &mut reader)?;
    scene.source_path = Some(path.to_path_buf());
    Ok(scene)
}

pub fn load_stl_from_bytes(name: &str, bytes: &[u8]) -> Result<SceneData, LoaderError> {
    let mut cursor = Cursor::new(bytes);
    load_stl_from_reader(name.to_string(), &mut cursor)
}

fn load_stl_from_reader<R: Read + Seek>(
    name: String,
    reader: &mut R,
) -> Result<SceneData, LoaderError> {
    let iter = stl_io::create_stl_reader(reader).map_err(|e| LoaderError::Stl(e.to_string()))?;
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    // STL files follow the CAD / 3D-printing Z-up convention; rotate -90° around X (x, z, -y)
    // to convert cleanly into our engine's right-handed Y-up coordinate system.
    let z_up_to_y_up = |v: stl_io::Vector<f32>| Vec3::new(v[0], v[2], -v[1]);

    for tri_res in iter {
        let tri = tri_res.map_err(|e| LoaderError::Stl(e.to_string()))?;
        let p0 = z_up_to_y_up(tri.vertices[0]);
        let p1 = z_up_to_y_up(tri.vertices[1]);
        let p2 = z_up_to_y_up(tri.vertices[2]);

        let raw_n = z_up_to_y_up(tri.normal);
        let computed_n = (p1 - p0).cross(p2 - p0);
        let normal = if computed_n.length_squared() > 1e-12 {
            computed_n.normalize()
        } else if raw_n.length_squared() > 1e-12 {
            raw_n.normalize()
        } else {
            Vec3::Y
        };

        let base = vertices.len() as u32;
        for p in [p0, p1, p2] {
            vertices.push(Vertex {
                position: p.to_array(),
                normal: normal.to_array(),
                tangent: [1.0, 0.0, 0.0, 1.0],
                uv: [0.0, 0.0],
                color: [1.0; 4],
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    if vertices.is_empty() {
        return Err(LoaderError::Stl("STL file contains no triangles".into()));
    }

    let bounds = compute_aabb(&vertices);

    let material = MaterialData {
        name: "CAD Satin Steel".to_string(),
        base_color_factor: [0.74, 0.78, 0.83, 1.0],
        metallic_factor: 0.25,
        roughness_factor: 0.36,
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
