use crate::geometry::{compute_aabb, compute_smooth_normals, generate_tangents};
use crate::types::{
    AlphaMode, MaterialData, MeshData, NodeTransform, PrimitiveData, SceneData, SceneNode,
    TextureData, Vertex,
};
use crate::LoaderError;
use std::collections::HashMap;
use std::io::Cursor;
use std::path::Path;

pub fn load_obj_from_path(path: &Path) -> Result<SceneData, LoaderError> {
    let options = tobj::LoadOptions {
        triangulate: true,
        single_index: true,
        ..Default::default()
    };
    let (models, mtls_res) =
        tobj::load_obj(path, &options).map_err(|e| LoaderError::Obj(e.to_string()))?;
    let base_dir = path.parent();
    let mtls = mtls_res.unwrap_or_default();
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("OBJ Model")
        .to_string();

    let mut scene = build_obj_scene(name, models, mtls, base_dir)?;
    scene.source_path = Some(path.to_path_buf());
    Ok(scene)
}

pub fn load_obj_from_bytes(name: &str, bytes: &[u8]) -> Result<SceneData, LoaderError> {
    let options = tobj::LoadOptions {
        triangulate: true,
        single_index: true,
        ..Default::default()
    };
    let mut cursor = Cursor::new(bytes);
    let (models, _) = tobj::load_obj_buf(&mut cursor, &options, |_| {
        Ok((Vec::new(), Default::default()))
    })
    .map_err(|e| LoaderError::Obj(e.to_string()))?;

    build_obj_scene(name.to_string(), models, Vec::new(), None)
}

fn build_obj_scene(
    name: String,
    models: Vec<tobj::Model>,
    mtls: Vec<tobj::Material>,
    base_dir: Option<&Path>,
) -> Result<SceneData, LoaderError> {
    if models.iter().all(|model| model.mesh.positions.is_empty()) {
        return Err(LoaderError::Obj("OBJ file contains no geometry".into()));
    }
    let mut textures: Vec<TextureData> = Vec::new();
    let mut tex_cache: HashMap<(String, bool), usize> = HashMap::new();

    let mut load_tex = |rel: &str, is_srgb: bool| -> Option<usize> {
        if rel.is_empty() {
            return None;
        }
        let dir = base_dir?;
        let key = (rel.to_string(), is_srgb);
        if let Some(&idx) = tex_cache.get(&key) {
            return Some(idx);
        }
        let full = dir.join(rel);
        let img = image::open(&full).ok()?.to_rgba8();
        let (width, height) = img.dimensions();
        let idx = textures.len();
        textures.push(TextureData {
            name: rel.to_string(),
            width,
            height,
            rgba: img.into_raw(),
            is_srgb,
        });
        tex_cache.insert(key, idx);
        Some(idx)
    };

    let mut materials: Vec<MaterialData> = mtls
        .iter()
        .map(|m| {
            let diffuse = m.diffuse.unwrap_or([0.78, 0.81, 0.85]);
            let alpha = m.dissolve.unwrap_or(1.0);
            let shininess = m.shininess.unwrap_or(32.0);
            let roughness = (2.0 / (shininess + 2.0)).sqrt().clamp(0.08, 0.95);
            let base_color_texture = m
                .diffuse_texture
                .as_deref()
                .and_then(|t| load_tex(t, true));
            let normal_texture = m
                .normal_texture
                .as_deref()
                .and_then(|t| load_tex(t, false));

            MaterialData {
                name: m.name.clone(),
                base_color_factor: [diffuse[0], diffuse[1], diffuse[2], alpha],
                metallic_factor: 0.1,
                roughness_factor: roughness,
                alpha_mode: if alpha < 0.99 {
                    AlphaMode::Blend
                } else {
                    AlphaMode::Opaque
                },
                base_color_texture,
                normal_texture,
                ..Default::default()
            }
        })
        .collect();

    if materials.is_empty() {
        materials.push(MaterialData::default());
    }

    let mut meshes = Vec::with_capacity(models.len());
    let mut nodes = Vec::with_capacity(models.len() + 1);
    let mut root_children = Vec::with_capacity(models.len());

    nodes.push(SceneNode {
        id: 0,
        name: name.clone(),
        parent: None,
        children: Vec::new(),
        mesh_index: None,
        local_transform: NodeTransform::default(),
        visible: true,
    });

    for (i, model) in models.into_iter().enumerate() {
        let m = model.mesh;
        let vert_count = m.positions.len() / 3;
        let has_normals = m.normals.len() == m.positions.len();
        let has_uvs = m.texcoords.len() == vert_count * 2;
        let has_colors = m.vertex_color.len() == vert_count * 3;

        let mut vertices = Vec::with_capacity(vert_count);
        for v in 0..vert_count {
            let position = [m.positions[v * 3], m.positions[v * 3 + 1], m.positions[v * 3 + 2]];
            let normal = if has_normals {
                [m.normals[v * 3], m.normals[v * 3 + 1], m.normals[v * 3 + 2]]
            } else {
                [0.0, 1.0, 0.0]
            };
            let uv = if has_uvs {
                [m.texcoords[v * 2], 1.0 - m.texcoords[v * 2 + 1]]
            } else {
                [0.0, 0.0]
            };
            let color = if has_colors {
                [
                    m.vertex_color[v * 3],
                    m.vertex_color[v * 3 + 1],
                    m.vertex_color[v * 3 + 2],
                    1.0,
                ]
            } else {
                [1.0; 4]
            };
            vertices.push(Vertex {
                position,
                normal,
                tangent: [1.0, 0.0, 0.0, 1.0],
                uv,
                color,
            });
        }

        if !has_normals {
            compute_smooth_normals(&mut vertices, &m.indices);
        }
        let mat_idx = m.material_id.filter(|&id| id < materials.len()).or(Some(0));
        if mat_idx
            .and_then(|i| materials.get(i))
            .map(|mat| mat.normal_texture.is_some())
            .unwrap_or(false)
        {
            generate_tangents(&mut vertices, &m.indices);
        }

        let bounds = compute_aabb(&vertices);
        let prim = PrimitiveData {
            vertices,
            indices: m.indices,
            material_index: mat_idx,
            bounds,
        };
        let mesh_name = if model.name.is_empty() {
            format!("Part_{i}")
        } else {
            model.name
        };
        let mesh_index = meshes.len();
        meshes.push(MeshData::from_primitives(mesh_name.clone(), vec![prim]));

        let node_id = nodes.len();
        root_children.push(node_id);
        nodes.push(SceneNode {
            id: node_id,
            name: mesh_name,
            parent: Some(0),
            children: Vec::new(),
            mesh_index: Some(mesh_index),
            local_transform: NodeTransform::default(),
            visible: true,
        });
    }

    nodes[0].children = root_children;

    let mut scene = SceneData {
        name,
        source_path: None,
        meshes,
        materials,
        textures,
        nodes,
        root_nodes: vec![0],
        animations: Vec::new(),
        bounds: Default::default(),
        total_vertices: 0,
        total_triangles: 0,
    };
    scene.recompute_bounds_and_stats();
    Ok(scene)
}
