//! Bad input must come back as `Err`, never as a panic.

use sonic_loaders::load_scene_from_bytes;

fn random_bytes() -> Vec<u8> {
    // Deterministic bytes that are neither text nor a valid model header.
    (0..=255u8)
        .map(|byte| byte.wrapping_mul(37).wrapping_add(11))
        .collect()
}

#[test]
fn bad_input_is_an_error_for_every_loader() {
    let random = random_bytes();
    for ext in ["glb", "obj", "stl", "ply"] {
        for (case, bytes) in [("empty", &[][..]), ("random", &random[..])] {
            let result = std::panic::catch_unwind(|| load_scene_from_bytes("bad", ext, bytes));
            let result = result.unwrap_or_else(|_| panic!("{ext} panicked on {case} input"));
            assert!(
                result.is_err(),
                "{ext} accepted {case} input as {:?}",
                result.map(|scene| scene.name)
            );
        }
    }
}

#[test]
fn truncated_files_are_errors_for_every_loader() {
    let truncated: [(&str, &[u8]); 4] = [
        ("glb", b"glTF"),
        ("obj", b"v 1.0 2.0"),
        ("stl", b"solid part\n facet normal"),
        ("ply", b"ply\nformat ascii 1.0\n"),
    ];
    for (ext, bytes) in truncated {
        let result = std::panic::catch_unwind(|| load_scene_from_bytes("bad", ext, bytes));
        let result = result.unwrap_or_else(|_| panic!("{ext} panicked on truncated input"));
        assert!(
            result.is_err(),
            "{ext} accepted truncated input as {:?}",
            result.map(|scene| scene.name)
        );
    }
}
