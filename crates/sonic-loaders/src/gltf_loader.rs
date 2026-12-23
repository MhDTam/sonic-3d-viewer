use crate::geometry::{
    compute_aabb, compute_smooth_normals, drop_invalid_triangles, generate_tangents,
};
use crate::types::{
    AlphaMode, AnimationChannel, AnimationClip, AnimationInterpolation, AnimationOutputs,
    MaterialData, MeshData, NodeTransform, PrimitiveData, SceneData, SceneNode, TextureData,
    Vertex,
};
use crate::LoaderError;
use glam::{Mat4, Quat, Vec2, Vec3};
use gltf::accessor::{DataType, Dimensions};
use gltf::animation::Property;
use gltf::mesh::Semantic;
use rayon::prelude::*;
use std::collections::HashSet;
use std::path::Path;

const MAX_DECODED_TEX_DIM: u32 = 2048;

pub fn load_gltf_from_path(path: &Path) -> Result<SceneData, LoaderError> {
    let bytes = std::fs::read(path)?;
    let base_dir = path.parent();
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Model")
        .to_string();
    let mut scene = load_gltf_internal(name, &bytes, base_dir)?;
    scene.source_path = Some(path.to_path_buf());
    Ok(scene)
}

pub fn load_gltf_from_bytes(name: &str, bytes: &[u8]) -> Result<SceneData, LoaderError> {
    load_gltf_internal(name.to_string(), bytes, None)
}

fn load_gltf_internal(
    name: String,
    bytes: &[u8],
    base_dir: Option<&Path>,
) -> Result<SceneData, LoaderError> {
    let gltf::Gltf { document, blob } = gltf::Gltf::from_slice_without_validation(bytes)
        .map_err(|e| LoaderError::Gltf(e.to_string()))?;
    let root = document.into_json();
    check_position_accessors_exist(&root)?;
    let document = gltf::Document::from_json(root).map_err(|e| LoaderError::Gltf(e.to_string()))?;

    // Import binary buffers cleanly (fast, zero image decoding here!)
    let buffers = gltf::import_buffers(&document, base_dir, blob)
        .map_err(|e| LoaderError::Gltf(e.to_string()))?;

    // Determine which image indices are sRGB (base_color / emissive)
    let mut srgb_images = HashSet::new();
    for mat in document.materials() {
        let pbr = mat.pbr_metallic_roughness();
        if let Some(info) = pbr.base_color_texture() {
            srgb_images.insert(info.texture().source().index());
        }
        if let Some(info) = mat.emissive_texture() {
            srgb_images.insert(info.texture().source().index());
        }
    }

    // Collect raw image sources first so ALL PNG/JPEG/WebP images decode + downscale IN PARALLEL across CPU cores!
    enum RawImageSource<'a> {
        Bytes(&'a [u8]),
        ExternalPath(std::path::PathBuf),
        DataUri(Vec<u8>),
    }

    let mut image_jobs: Vec<(usize, String, bool, RawImageSource<'_>)> = Vec::new();
    for img in document.images() {
        let idx = img.index();
        let tex_name = img
            .name()
            .map(str::to_string)
            .unwrap_or_else(|| format!("Texture_{idx}"));
        let is_srgb = srgb_images.contains(&idx);
        let src = match img.source() {
            gltf::image::Source::View { view, .. } => {
                let buf = &buffers[view.buffer().index()].0;
                let start = view.offset();
                let end = (start + view.length()).min(buf.len());
                RawImageSource::Bytes(&buf[start..end])
            }
            gltf::image::Source::Uri { uri, .. } => {
                if let Some(comma) = uri.find(',') {
                    if uri[..comma].contains(";base64") {
                        let decoded = decode_base64_simple(&uri[comma + 1..]);
                        RawImageSource::DataUri(decoded)
                    } else {
                        RawImageSource::DataUri(Vec::new())
                    }
                } else if let Some(dir) = base_dir {
                    RawImageSource::ExternalPath(dir.join(uri))
                } else {
                    RawImageSource::DataUri(Vec::new())
                }
            }
        };
        image_jobs.push((idx, tex_name, is_srgb, src));
    }

    // Parallel multi-core image decoding + fast 2x box downscaling to <= 2048px!
    let textures: Vec<TextureData> = image_jobs
        .into_par_iter()
        .map(|(_, tex_name, is_srgb, src)| {
            let decoded = match src {
                RawImageSource::Bytes(slice) => image::load_from_memory(slice).ok(),
                RawImageSource::DataUri(vec) => image::load_from_memory(&vec).ok(),
                RawImageSource::ExternalPath(p) => image::open(p).ok(),
            };
            if let Some(dyn_img) = decoded {
                let rgba_img = dyn_img.to_rgba8();
                let (w, h, rgba) =
                    fast_downscale_rgba(rgba_img.width(), rgba_img.height(), rgba_img.into_raw(), MAX_DECODED_TEX_DIM);
                TextureData {
                    name: tex_name,
                    width: w,
                    height: h,
                    rgba,
                    is_srgb,
                }
            } else {
                TextureData {
                    name: tex_name,
                    width: 1,
                    height: 1,
                    rgba: vec![255, 255, 255, 255],
                    is_srgb,
                }
            }
        })
        .collect();

    let mut materials: Vec<MaterialData> = document
        .materials()
        .enumerate()
        .map(|(idx, mat)| {
            let pbr = mat.pbr_metallic_roughness();
            let alpha_mode = match mat.alpha_mode() {
                gltf::material::AlphaMode::Opaque => AlphaMode::Opaque,
                gltf::material::AlphaMode::Mask => AlphaMode::Mask(mat.alpha_cutoff().unwrap_or(0.5)),
                gltf::material::AlphaMode::Blend => AlphaMode::Blend,
            };
            let emissive_strength = mat.emissive_strength().unwrap_or(1.0);
            let ef = mat.emissive_factor();

            MaterialData {
                name: mat
                    .name()
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("Material_{idx}")),
                base_color_factor: pbr.base_color_factor(),
                metallic_factor: pbr.metallic_factor(),
                roughness_factor: pbr.roughness_factor(),
                emissive_factor: [
                    ef[0] * emissive_strength,
                    ef[1] * emissive_strength,
                    ef[2] * emissive_strength,
                ],
                normal_scale: mat.normal_texture().map(|t| t.scale()).unwrap_or(1.0),
                occlusion_strength: mat.occlusion_texture().map(|t| t.strength()).unwrap_or(1.0),
                alpha_mode,
                double_sided: mat.double_sided(),
                unlit: mat.unlit(),
                base_color_texture: pbr
                    .base_color_texture()
                    .map(|t| t.texture().source().index()),
                metallic_roughness_texture: pbr
                    .metallic_roughness_texture()
                    .map(|t| t.texture().source().index()),
                normal_texture: mat.normal_texture().map(|t| t.texture().source().index()),
                occlusion_texture: mat
                    .occlusion_texture()
                    .map(|t| t.texture().source().index()),
                emissive_texture: mat
                    .emissive_texture()
                    .map(|t| t.texture().source().index()),
            }
        })
        .collect();

    if materials.is_empty() {
        materials.push(MaterialData::default());
    }

    // Parallel mesh extraction across all CPU cores!
    let gltf_meshes: Vec<gltf::Mesh<'_>> = document.meshes().collect();
    let meshes: Vec<MeshData> = gltf_meshes
        .par_iter()
        .enumerate()
        .map(|(mesh_idx, mesh)| -> Result<MeshData, LoaderError> {
            let mesh_name = mesh
                .name()
                .map(str::to_string)
                .unwrap_or_else(|| format!("Mesh_{mesh_idx}"));
            let mut primitives = Vec::new();

            for primitive in mesh.primitives() {
                if primitive.mode() != gltf::mesh::Mode::Triangles {
                    continue;
                }
                check_primitive_accessors(&primitive)?;
                let reader = primitive.reader(|buffer| Some(&buffers[buffer.index()]));
                let Some(positions_iter) = reader.read_positions() else {
                    continue;
                };
                let positions: Vec<[f32; 3]> = positions_iter.collect();
                let vert_count = positions.len();
                if vert_count == 0 {
                    continue;
                }

                let normals: Option<Vec<[f32; 3]>> =
                    reader.read_normals().map(|iter| iter.collect());
                let tangents: Option<Vec<[f32; 4]>> =
                    reader.read_tangents().map(|iter| iter.collect());
                let mut uvs: Vec<[f32; 2]> = reader
                    .read_tex_coords(0)
                    .map(|iter| iter.into_f32().collect())
                    .unwrap_or_else(|| vec![[0.0, 0.0]; vert_count]);

                if let Some(tex_transform) = primitive
                    .material()
                    .pbr_metallic_roughness()
                    .base_color_texture()
                    .and_then(|t| t.texture_transform())
                {
                    let offset = Vec2::from_array(tex_transform.offset());
                    let scale = Vec2::from_array(tex_transform.scale());
                    let rot = tex_transform.rotation();
                    let (sin_r, cos_r) = rot.sin_cos();
                    for uv in &mut uvs {
                        let s = Vec2::new(uv[0] * scale.x, uv[1] * scale.y);
                        let r =
                            Vec2::new(s.x * cos_r + s.y * sin_r, -s.x * sin_r + s.y * cos_r);
                        let out = r + offset;
                        *uv = [out.x, out.y];
                    }
                }

                let colors: Option<Vec<[f32; 4]>> = reader
                    .read_colors(0)
                    .map(|iter| iter.into_rgba_f32().collect());

                let mut indices: Vec<u32> = reader
                    .read_indices()
                    .map(|iter| iter.into_u32().collect())
                    .unwrap_or_else(|| (0..vert_count as u32).collect());
                drop_invalid_triangles(&mut indices, vert_count);

                let has_normals = normals.is_some();
                let has_tangents = tangents.is_some();
                let needs_normal_map = primitive.material().normal_texture().is_some();

                let mut vertices = Vec::with_capacity(vert_count);
                for (i, position) in positions.iter().enumerate() {
                    vertices.push(Vertex {
                        position: *position,
                        normal: normals
                            .as_ref()
                            .and_then(|n| n.get(i).copied())
                            .unwrap_or([0.0, 1.0, 0.0]),
                        tangent: tangents
                            .as_ref()
                            .and_then(|t| t.get(i).copied())
                            .unwrap_or([1.0, 0.0, 0.0, 1.0]),
                        uv: uvs.get(i).copied().unwrap_or([0.0, 0.0]),
                        color: colors
                            .as_ref()
                            .and_then(|c| c.get(i).copied())
                            .unwrap_or([1.0, 1.0, 1.0, 1.0]),
                    });
                }

                if !has_normals {
                    compute_smooth_normals(&mut vertices, &indices);
                }
                // Only compute tangents when the material actually uses a normal map!
                if !has_tangents && needs_normal_map {
                    generate_tangents(&mut vertices, &indices);
                }

                let bounds = compute_aabb(&vertices);
                let material_index = primitive.material().index().or(Some(0));

                primitives.push(PrimitiveData {
                    vertices,
                    indices,
                    material_index,
                    bounds,
                });
            }

            Ok(MeshData::from_primitives(mesh_name, primitives))
        })
        .collect::<Result<_, _>>()?;

    // Scene Graph Nodes
    let node_count = document.nodes().len();
    let mut nodes: Vec<SceneNode> = Vec::with_capacity(node_count);
    let mut parents: Vec<Option<usize>> = vec![None; node_count];

    for node in document.nodes() {
        for child in node.children() {
            parents[child.index()] = Some(node.index());
        }
    }

    for node in document.nodes() {
        let local_transform = match node.transform() {
            gltf::scene::Transform::Decomposed {
                translation,
                rotation,
                scale,
            } => NodeTransform {
                translation: Vec3::from_array(translation),
                rotation: Quat::from_xyzw(rotation[0], rotation[1], rotation[2], rotation[3])
                    .normalize(),
                scale: Vec3::from_array(scale),
            },
            gltf::scene::Transform::Matrix { matrix } => {
                NodeTransform::from_mat4(Mat4::from_cols_array_2d(&matrix))
            }
        };

        let idx = node.index();
        let node_name = node
            .name()
            .map(str::to_string)
            .or_else(|| node.mesh().and_then(|m| m.name().map(str::to_string)))
            .unwrap_or_else(|| format!("Node_{idx}"));

        nodes.push(SceneNode {
            id: idx,
            name: node_name,
            parent: parents[idx],
            children: node.children().map(|c| c.index()).collect(),
            mesh_index: node.mesh().map(|m| m.index()),
            local_transform,
            visible: true,
        });
    }

    let root_nodes: Vec<usize> = if let Some(scene) = document
        .default_scene()
        .or_else(|| document.scenes().next())
    {
        scene.nodes().map(|n| n.index()).collect()
    } else {
        nodes
            .iter()
            .filter(|n| n.parent.is_none())
            .map(|n| n.id)
            .collect()
    };

    // Animations
    let mut animations = Vec::new();
    for (anim_idx, anim) in document.animations().enumerate() {
        let mut channels = Vec::new();
        let mut duration = 0.0f32;

        for channel in anim.channels() {
            if channel.target().property() == Property::MorphTargetWeights {
                continue;
            }
            check_channel_accessors(&channel)?;
            let reader = channel.reader(|buffer| Some(&buffers[buffer.index()]));
            let Some(inputs) = reader.read_inputs() else {
                continue;
            };
            let timestamps: Vec<f32> = inputs.collect();
            if let Some(&last) = timestamps.last() {
                duration = duration.max(last);
            }
            let interpolation = match channel.sampler().interpolation() {
                gltf::animation::Interpolation::Step => AnimationInterpolation::Step,
                gltf::animation::Interpolation::Linear => AnimationInterpolation::Linear,
                gltf::animation::Interpolation::CubicSpline => AnimationInterpolation::CubicSpline,
            };
            let Some(raw_outputs) = reader.read_outputs() else {
                continue;
            };
            let outputs = match raw_outputs {
                gltf::animation::util::ReadOutputs::Translations(iter) => {
                    AnimationOutputs::Translations(iter.map(Vec3::from_array).collect())
                }
                gltf::animation::util::ReadOutputs::Rotations(iter) => AnimationOutputs::Rotations(
                    iter.into_f32()
                        .map(|q| Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize())
                        .collect(),
                ),
                gltf::animation::util::ReadOutputs::Scales(iter) => {
                    AnimationOutputs::Scales(iter.map(Vec3::from_array).collect())
                }
                gltf::animation::util::ReadOutputs::MorphTargetWeights(_) => continue,
            };

            channels.push(AnimationChannel {
                target_node: channel.target().node().index(),
                timestamps,
                outputs,
                interpolation,
            });
        }

        if !channels.is_empty() {
            animations.push(AnimationClip {
                name: anim
                    .name()
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("Animation_{anim_idx}")),
                duration: duration.max(0.001),
                channels,
            });
        }
    }

    let mut scene = SceneData {
        name,
        source_path: None,
        meshes,
        materials,
        textures,
        nodes,
        root_nodes,
        animations,
        bounds: Default::default(),
        total_vertices: 0,
        total_triangles: 0,
    };
    scene.recompute_bounds_and_stats();
    Ok(scene)
}

/// `gltf` 1.4 indexes `accessors` with each primitive's POSITION index during validation
/// before that index has been checked, so a bad index panics instead of returning an error.
fn check_position_accessors_exist(root: &gltf::json::Root) -> Result<(), LoaderError> {
    let position = gltf::json::validation::Checked::Valid(gltf::json::mesh::Semantic::Positions);
    for mesh in &root.meshes {
        for primitive in &mesh.primitives {
            if let Some(index) = primitive.attributes.get(&position) {
                if index.value() >= root.accessors.len() {
                    return Err(LoaderError::Gltf(format!(
                        "POSITION refers to accessor {}, which does not exist",
                        index.value()
                    )));
                }
            }
        }
    }
    Ok(())
}

/// The `gltf` readers assume every accessor has a type the glTF spec allows for its use
/// and panic otherwise, so reject anything else before reading.
fn check_accessor(
    accessor: Option<gltf::Accessor<'_>>,
    what: &str,
    data_types: &[DataType],
    dimensions: &[Dimensions],
) -> Result<(), LoaderError> {
    match accessor {
        Some(acc)
            if !data_types.contains(&acc.data_type())
                || !dimensions.contains(&acc.dimensions()) =>
        {
            Err(LoaderError::Gltf(format!(
                "{what} accessor {} has unsupported type {:?} {:?}",
                acc.index(),
                acc.data_type(),
                acc.dimensions()
            )))
        }
        _ => Ok(()),
    }
}

fn check_primitive_accessors(primitive: &gltf::Primitive<'_>) -> Result<(), LoaderError> {
    use DataType::{F32, U16, U32, U8};
    use Dimensions::{Scalar, Vec2, Vec3, Vec4};

    check_accessor(
        primitive.get(&Semantic::Positions),
        "POSITION",
        &[F32],
        &[Vec3],
    )?;
    check_accessor(primitive.get(&Semantic::Normals), "NORMAL", &[F32], &[Vec3])?;
    check_accessor(
        primitive.get(&Semantic::Tangents),
        "TANGENT",
        &[F32],
        &[Vec4],
    )?;
    check_accessor(
        primitive.get(&Semantic::TexCoords(0)),
        "TEXCOORD_0",
        &[F32, U8, U16],
        &[Vec2],
    )?;
    check_accessor(
        primitive.get(&Semantic::Colors(0)),
        "COLOR_0",
        &[F32, U8, U16],
        &[Vec3, Vec4],
    )?;
    check_accessor(primitive.indices(), "indices", &[U8, U16, U32], &[Scalar])
}

fn check_channel_accessors(channel: &gltf::animation::Channel<'_>) -> Result<(), LoaderError> {
    use DataType::{F32, I16, I8, U16, U8};
    use Dimensions::{Scalar, Vec3, Vec4};

    let sampler = channel.sampler();
    check_accessor(Some(sampler.input()), "animation input", &[F32], &[Scalar])?;
    match channel.target().property() {
        Property::Translation | Property::Scale => {
            check_accessor(Some(sampler.output()), "animation output", &[F32], &[Vec3])
        }
        Property::Rotation => check_accessor(
            Some(sampler.output()),
            "animation output",
            &[F32, I8, U8, I16, U16],
            &[Vec4],
        ),
        Property::MorphTargetWeights => Ok(()),
    }
}

/// Ultra-fast 2x box downscaler (orders of magnitude faster than general Lanczos/Triangle resize!)
fn fast_downscale_rgba(mut w: u32, mut h: u32, mut data: Vec<u8>, max_dim: u32) -> (u32, u32, Vec<u8>) {
    while w > max_dim || h > max_dim {
        let nw = (w / 2).max(1);
        let nh = (h / 2).max(1);
        let mut out = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            let sy0 = (y * 2).min(h - 1) as usize;
            let sy1 = (y * 2 + 1).min(h - 1) as usize;
            let row0 = sy0 * (w as usize) * 4;
            let row1 = sy1 * (w as usize) * 4;
            let dst_row = (y as usize) * (nw as usize) * 4;
            for x in 0..nw {
                let sx0 = (x * 2).min(w - 1) as usize * 4;
                let sx1 = (x * 2 + 1).min(w - 1) as usize * 4;
                let dst = dst_row + (x as usize) * 4;
                for c in 0..4 {
                    let sum = data[row0 + sx0 + c] as u32
                        + data[row0 + sx1 + c] as u32
                        + data[row1 + sx0 + c] as u32
                        + data[row1 + sx1 + c] as u32;
                    out[dst + c] = (sum >> 2) as u8;
                }
            }
        }
        w = nw;
        h = nh;
        data = out;
    }
    (w, h, data)
}

fn decode_base64_simple(input: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => continue,
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    out
}
