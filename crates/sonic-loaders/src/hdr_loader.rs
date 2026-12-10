use crate::types::HdrImage;
use crate::LoaderError;
use std::io::Cursor;
use std::path::Path;

pub fn load_hdr_from_path(path: &Path) -> Result<HdrImage, LoaderError> {
    let bytes = std::fs::read(path)?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("HDR Environment")
        .to_string();
    load_hdr_from_bytes(&name, &bytes)
}

pub fn load_hdr_from_bytes(name: &str, bytes: &[u8]) -> Result<HdrImage, LoaderError> {
    let decoder = image::codecs::hdr::HdrDecoder::new(Cursor::new(bytes))
        .map_err(|e| LoaderError::Hdr(e.to_string()))?;
    let meta = decoder.metadata();
    let width = meta.width;
    let height = meta.height;

    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Hdr)
        .map_err(|e| LoaderError::Hdr(e.to_string()))?
        .into_rgb32f();

    let pixels: Vec<[f32; 4]> = img
        .pixels()
        .map(|p| [p.0[0], p.0[1], p.0[2], 1.0])
        .collect();

    Ok(HdrImage {
        name: name.to_string(),
        width,
        height,
        pixels,
    })
}
