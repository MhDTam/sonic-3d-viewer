use sonic_loaders::{load_scene_from_bytes, LoaderError};

const ASCII_POSITIONS: &str = "\
ply
format ascii 1.0
element vertex 3
property float x
property float y
property float z
element face 1
property list uchar int vertex_indices
end_header
0 0 0
1 0 0
0 1 0
3 0 1 2
";

const ASCII_COLORS_AND_NORMALS: &str = "\
ply
format ascii 1.0
element vertex 3
property float x
property float y
property float z
property float nx
property float ny
property float nz
property uchar red
property uchar green
property uchar blue
element face 1
property list uchar int vertex_indices
end_header
0 0 0 0 0 1 255 0 0
1 0 0 0 0 1 0 255 0
0 1 0 0 0 1 0 0 255
3 0 1 2
";

fn binary_little_endian_triangle() -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(
        b"ply\n\
          format binary_little_endian 1.0\n\
          element vertex 3\n\
          property float x\n\
          property float y\n\
          property float z\n\
          element face 1\n\
          property list uchar int vertex_indices\n\
          end_header\n",
    );

    for vertex in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
        for value in vertex {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }

    bytes.push(3);
    for index in 0u32..3 {
        bytes.extend_from_slice(&index.to_le_bytes());
    }
    bytes
}

#[test]
fn ascii_positions_load_as_one_triangle() {
    let scene = load_scene_from_bytes("tri", "ply", ASCII_POSITIONS.as_bytes())
        .expect("ASCII PLY should parse");

    assert_eq!(scene.total_vertices, 3);
    assert_eq!(scene.total_triangles, 1);
    assert_eq!(scene.meshes.len(), 1);
    assert_eq!(scene.meshes[0].primitives[0].indices, vec![0, 1, 2]);
    assert!(scene.bounds.is_valid());
    assert_eq!(scene.bounds.max.x, 1.0);
    assert_eq!(scene.bounds.max.y, 1.0);
}

#[test]
fn ascii_colors_and_normals_are_kept_per_vertex() {
    let scene = load_scene_from_bytes("colors", "ply", ASCII_COLORS_AND_NORMALS.as_bytes())
        .expect("ASCII PLY with colors should parse");

    let vertices = &scene.meshes[0].primitives[0].vertices;
    assert_eq!(vertices.len(), 3);
    assert_eq!(vertices[0].color, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(vertices[1].color, [0.0, 1.0, 0.0, 1.0]);
    assert_eq!(vertices[2].color, [0.0, 0.0, 1.0, 1.0]);
    for vertex in vertices {
        assert_eq!(vertex.normal, [0.0, 0.0, 1.0]);
    }
}

#[test]
fn binary_little_endian_triangle_loads() {
    let scene = load_scene_from_bytes("binary", "ply", &binary_little_endian_triangle())
        .expect("binary little-endian PLY should parse");

    assert_eq!(scene.total_vertices, 3);
    assert_eq!(scene.total_triangles, 1);
    assert_eq!(scene.meshes[0].primitives[0].indices, vec![0, 1, 2]);
    assert_eq!(
        scene.meshes[0].primitives[0].vertices[1].position,
        [1.0, 0.0, 0.0]
    );
}

#[test]
fn malformed_ply_returns_an_error_instead_of_panicking() {
    let error = load_scene_from_bytes("broken", "ply", b"not a ply file").unwrap_err();
    assert!(matches!(error, LoaderError::Ply(_)), "got {error:?}");

    let truncated_header = b"ply\nformat ascii 1.0\nelement vertex 1\nproperty float x\n";
    let error = load_scene_from_bytes("truncated", "ply", truncated_header).unwrap_err();
    assert!(matches!(error, LoaderError::Ply(_)), "got {error:?}");
}
