use sonic_loaders::{load_scene_from_bytes, load_scene_from_path};

const QUAD: &str = "\
v 0 0 0
v 1 0 0
v 1 1 0
v 0 1 0
f 1 2 3 4
";

const PENTAGON: &str = "\
v 0 0 0
v 1 0 0
v 1 1 0
v 0.5 1.5 0
v 0 1 0
f 1 2 3 4 5
";

const TRIANGLE_WITHOUT_NORMALS: &str = "\
v 0 0 0
v 1 0 0
v 0 1 0
f 1 2 3
";

const NEGATIVE_INDICES: &str = "\
v 0 0 0
v 1 0 0
v 0 1 0
f -3 -2 -1
";

#[test]
fn quads_are_split_into_two_triangles() {
    let scene = load_scene_from_bytes("quad", "obj", QUAD.as_bytes()).expect("quad should load");

    assert_eq!(scene.total_vertices, 4);
    assert_eq!(scene.total_triangles, 2);
    assert_eq!(scene.meshes[0].primitives[0].indices.len(), 6);
}

#[test]
fn n_gons_are_fan_triangulated() {
    let scene =
        load_scene_from_bytes("pentagon", "obj", PENTAGON.as_bytes()).expect("n-gon should load");

    assert_eq!(scene.total_vertices, 5);
    assert_eq!(scene.total_triangles, 3);
    assert_eq!(scene.meshes[0].primitives[0].indices.len(), 9);
}

#[test]
fn negative_indices_resolve_relative_to_the_vertices_seen_so_far() {
    let scene = load_scene_from_bytes("relative", "obj", NEGATIVE_INDICES.as_bytes())
        .expect("relative indices should load");

    let primitive = &scene.meshes[0].primitives[0];
    assert_eq!(primitive.indices, vec![0, 1, 2]);
    assert_eq!(primitive.vertices[0].position, [0.0, 0.0, 0.0]);
    assert_eq!(primitive.vertices[1].position, [1.0, 0.0, 0.0]);
    assert_eq!(primitive.vertices[2].position, [0.0, 1.0, 0.0]);
}

#[test]
fn missing_normals_are_generated() {
    let scene = load_scene_from_bytes("smooth", "obj", TRIANGLE_WITHOUT_NORMALS.as_bytes())
        .expect("OBJ without normals should load");

    for vertex in &scene.meshes[0].primitives[0].vertices {
        assert_ne!(
            vertex.normal,
            [0.0, 1.0, 0.0],
            "placeholder normal was kept"
        );
        let length =
            (vertex.normal[0].powi(2) + vertex.normal[1].powi(2) + vertex.normal[2].powi(2)).sqrt();
        assert!(
            (length - 1.0).abs() < 1e-3,
            "normal is not unit length: {length}"
        );
        assert!(
            vertex.normal[2].abs() > 0.9,
            "normal does not face the triangle: {:?}",
            vertex.normal
        );
    }
}

#[test]
fn a_missing_mtl_file_falls_back_to_the_default_material() {
    let dir = std::env::temp_dir().join(format!("sonic-obj-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("missing-mtl.obj");
    let obj = format!("mtllib does-not-exist.mtl\n{TRIANGLE_WITHOUT_NORMALS}");
    std::fs::write(&path, obj).unwrap();

    let scene = load_scene_from_path(&path).expect("a missing mtl must not fail the model");

    assert_eq!(scene.materials.len(), 1);
    assert_eq!(scene.materials[0].name, "Default Material");
    assert_eq!(scene.total_triangles, 1);
    let _ = std::fs::remove_dir_all(&dir);
}
