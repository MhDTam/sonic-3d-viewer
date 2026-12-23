//! Loaders must return an error, never panic, whatever bytes they are given.

use sonic_loaders::{load_scene_from_bytes, SceneData};

const FORMATS: [&str; 4] = ["glb", "obj", "stl", "ply"];

/// Small xorshift generator so the "random" inputs are the same on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next() as u8).collect()
    }
}

fn f32_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

const TRIANGLE: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];

fn glb(json: &str, bin: &[u8]) -> Vec<u8> {
    let mut json = json.as_bytes().to_vec();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let mut bin = bin.to_vec();
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let total = 12 + 8 + json.len() + 8 + bin.len();

    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    out
}

/// One triangle whose POSITION accessor and attributes can be swapped out per test.
fn triangle_glb(accessors: &str, attributes: &str, extra: &str) -> Vec<u8> {
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},
            "buffers":[{{"byteLength":36}}],
            "bufferViews":[{{"buffer":0,"byteLength":36}}],
            "accessors":[{accessors}],
            "meshes":[{{"primitives":[{{"attributes":{attributes}}}]}}],
            "nodes":[{{"mesh":0}}],
            "scenes":[{{"nodes":[0]}}]{extra}}}"#
    );
    glb(&json, &f32_bytes(&TRIANGLE))
}

const POSITION_ACCESSOR: &str =
    r#"{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}"#;

fn valid_sample(ext: &str) -> Vec<u8> {
    match ext {
        "glb" => triangle_glb(POSITION_ACCESSOR, r#"{"POSITION":0}"#, ""),
        "obj" => b"v 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 1 0\nvn 0 0 1\nf 1//1 2//1 4//1 3//1\n".to_vec(),
        "stl" => {
            let mut out = vec![0u8; 80];
            out.extend_from_slice(&1u32.to_le_bytes());
            out.extend(f32_bytes(&[0.0, 0.0, 1.0]));
            out.extend(f32_bytes(&TRIANGLE));
            out.extend_from_slice(&[0, 0]);
            out
        }
        "ply" => b"ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\n\
property float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nelement face 1\n\
property list uchar int vertex_indices\nend_header\n0 0 0 255 0 0\n1 0 0 0 255 0\n0 1 0 0 0 255\n3 0 1 2\n"
            .to_vec(),
        _ => unreachable!(),
    }
}

/// Every index of a loaded scene must point at a vertex of its own primitive.
fn assert_indices_in_range(scene: &SceneData, context: &str) {
    for mesh in &scene.meshes {
        for prim in &mesh.primitives {
            assert!(
                prim.indices.len().is_multiple_of(3),
                "{context}: partial triangle"
            );
            assert!(
                prim.indices
                    .iter()
                    .all(|&i| (i as usize) < prim.vertices.len()),
                "{context}: index out of range"
            );
        }
    }
}

#[test]
fn valid_samples_load() {
    for ext in FORMATS {
        let scene = load_scene_from_bytes("sample", ext, &valid_sample(ext))
            .unwrap_or_else(|e| panic!("{ext}: {e}"));
        assert!(scene.total_triangles >= 1, "{ext}");
        assert_indices_in_range(&scene, ext);
    }
}

#[test]
fn empty_input_is_an_error() {
    for ext in FORMATS {
        assert!(load_scene_from_bytes("empty", ext, &[]).is_err(), "{ext}");
    }
}

#[test]
fn random_bytes_are_an_error() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for ext in FORMATS {
        for case in 0..300 {
            let len = 1 + (rng.next() % 512) as usize;
            let bytes = rng.bytes(len);
            assert!(
                load_scene_from_bytes("random", ext, &bytes).is_err(),
                "{ext}: random case {case} loaded"
            );
        }
    }
}

#[test]
fn truncated_input_never_panics() {
    for ext in FORMATS {
        let sample = valid_sample(ext);
        for len in 0..sample.len() {
            // Text formats can still be valid when cut short, so only require no panic
            // and a scene that is safe to use.
            if let Ok(scene) = load_scene_from_bytes("truncated", ext, &sample[..len]) {
                assert_indices_in_range(&scene, &format!("{ext} cut at {len}"));
            }
        }
    }
}

#[test]
fn corrupted_bytes_never_panic() {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for ext in FORMATS {
        let sample = valid_sample(ext);
        for case in 0..2000 {
            let mut bytes = sample.clone();
            for _ in 0..1 + rng.next() % 4 {
                let at = (rng.next() as usize) % bytes.len();
                bytes[at] = rng.next() as u8;
            }
            if let Ok(scene) = load_scene_from_bytes("corrupted", ext, &bytes) {
                assert_indices_in_range(&scene, &format!("{ext} case {case}"));
            }
        }
    }
}

#[test]
fn gltf_with_invalid_accessors_is_an_error() {
    let scalar_accessor = r#"{"bufferView":0,"componentType":5126,"count":3,"type":"SCALAR"}"#;
    let cases = [
        (
            "POSITION points at a missing accessor",
            triangle_glb(POSITION_ACCESSOR, r#"{"POSITION":5}"#, ""),
        ),
        (
            "POSITION stored as unsigned bytes",
            triangle_glb(
                &POSITION_ACCESSOR.replace("5126", "5121"),
                r#"{"POSITION":0}"#,
                "",
            ),
        ),
        (
            "NORMAL stored as VEC2",
            triangle_glb(
                &format!(
                    "{POSITION_ACCESSOR},{}",
                    scalar_accessor.replace("SCALAR", "VEC2")
                ),
                r#"{"POSITION":0,"NORMAL":1}"#,
                "",
            ),
        ),
        (
            "COLOR_0 stored as SCALAR",
            triangle_glb(
                &format!("{POSITION_ACCESSOR},{scalar_accessor}"),
                r#"{"POSITION":0,"COLOR_0":1}"#,
                "",
            ),
        ),
        (
            "indices stored as floats",
            triangle_glb(
                &format!("{POSITION_ACCESSOR},{scalar_accessor}"),
                r#"{"POSITION":0},"indices":1"#,
                "",
            ),
        ),
        (
            "rotation output stored as SCALAR",
            triangle_glb(
                &format!("{POSITION_ACCESSOR},{scalar_accessor}"),
                r#"{"POSITION":0}"#,
                r#","animations":[{"channels":[{"sampler":0,"target":{"node":0,"path":"rotation"}}],
                    "samplers":[{"input":1,"output":1}]}]"#,
            ),
        ),
    ];
    for (name, bytes) in cases {
        assert!(
            load_scene_from_bytes("bad", "glb", &bytes).is_err(),
            "{name}"
        );
    }
}

#[test]
fn triangles_with_out_of_range_indices_are_dropped() {
    // Two triangles: one valid, one that refers to vertex 7 of 3.
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},
            "buffers":[{{"byteLength":48}}],
            "bufferViews":[{{"buffer":0,"byteLength":36}},{{"buffer":0,"byteOffset":36,"byteLength":12}}],
            "accessors":[{POSITION_ACCESSOR},{{"bufferView":1,"componentType":5123,"count":6,"type":"SCALAR"}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"indices":1}}]}}],
            "nodes":[{{"mesh":0}}],
            "scenes":[{{"nodes":[0]}}]}}"#
    );
    let mut bin = f32_bytes(&TRIANGLE);
    for i in [0u16, 1, 2, 0, 1, 7] {
        bin.extend_from_slice(&i.to_le_bytes());
    }
    let scene = load_scene_from_bytes("indices", "glb", &glb(&json, &bin)).expect("glb loads");
    assert_eq!(scene.total_triangles, 1);
    assert_indices_in_range(&scene, "glb");

    let ply = b"ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\n\
property float z\nelement face 3\nproperty list uchar int vertex_indices\nend_header\n\
0 0 0\n1 0 0\n0 1 0\n3 0 1 2\n3 0 1 9\n3 0 1 -1\n";
    let scene = load_scene_from_bytes("indices", "ply", ply).expect("ply loads");
    assert_eq!(scene.total_triangles, 1);
    assert_indices_in_range(&scene, "ply");
}
