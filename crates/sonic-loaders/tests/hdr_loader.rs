use sonic_loaders::hdr_loader::load_hdr_from_bytes;
use sonic_loaders::LoaderError;

fn tiny_hdr() -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 2 +X 2\n");
    // Four flat RGBE pixels of about 0.5.
    for _ in 0..4 {
        bytes.extend_from_slice(&[128, 128, 128, 128]);
    }
    bytes
}

#[test]
fn a_small_flat_image_keeps_its_size_and_pixels() {
    let image = load_hdr_from_bytes("studio", &tiny_hdr()).expect("a small HDR should load");

    assert_eq!(image.name, "studio");
    assert_eq!(image.width, 2);
    assert_eq!(image.height, 2);
    assert_eq!(image.pixels.len(), 4);
    for pixel in &image.pixels {
        assert!(
            (pixel[0] - 0.5).abs() < 0.01,
            "unexpected red channel: {pixel:?}"
        );
        assert_eq!(pixel[0], pixel[1]);
        assert_eq!(pixel[1], pixel[2]);
        assert_eq!(pixel[3], 1.0);
    }
}

#[test]
fn invalid_bytes_return_a_hdr_error() {
    let error = load_hdr_from_bytes("broken", b"not an hdr image").unwrap_err();
    assert!(matches!(error, LoaderError::Hdr(_)), "got {error:?}");
}

#[test]
fn a_truncated_image_returns_a_hdr_error() {
    let mut bytes = tiny_hdr();
    bytes.truncate(bytes.len() - 4);

    let error = load_hdr_from_bytes("truncated", &bytes).unwrap_err();
    assert!(matches!(error, LoaderError::Hdr(_)), "got {error:?}");
}
