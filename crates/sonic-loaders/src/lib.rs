pub mod geometry;
pub mod gltf_loader;
pub mod hdr_loader;
pub mod obj_loader;
pub mod ply_loader;
pub mod stl_loader;
pub mod types;

pub use types::*;

use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LoaderError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Unsupported file format: {0}")]
    UnsupportedFormat(String),
    #[error("glTF/GLB error: {0}")]
    Gltf(String),
    #[error("OBJ error: {0}")]
    Obj(String),
    #[error("STL error: {0}")]
    Stl(String),
    #[error("PLY error: {0}")]
    Ply(String),
    #[error("HDR environment error: {0}")]
    Hdr(String),
}

pub fn supported_model_extensions() -> &'static [&'static str] {
    &["glb", "gltf", "obj", "stl", "ply"]
}

pub fn is_hdr_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("hdr"))
        .unwrap_or(false)
}

pub fn load_scene_from_path(path: &Path) -> Result<SceneData, LoaderError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "glb" | "gltf" => gltf_loader::load_gltf_from_path(path),
        "obj" => obj_loader::load_obj_from_path(path),
        "stl" => stl_loader::load_stl_from_path(path),
        "ply" => ply_loader::load_ply_from_path(path),
        other => Err(LoaderError::UnsupportedFormat(other.to_string())),
    }
}

pub fn load_scene_from_bytes(name: &str, ext: &str, bytes: &[u8]) -> Result<SceneData, LoaderError> {
    match ext.to_ascii_lowercase().as_str() {
        "glb" | "gltf" => gltf_loader::load_gltf_from_bytes(name, bytes),
        "obj" => obj_loader::load_obj_from_bytes(name, bytes),
        "stl" => stl_loader::load_stl_from_bytes(name, bytes),
        "ply" => ply_loader::load_ply_from_bytes(name, bytes),
        other => Err(LoaderError::UnsupportedFormat(other.to_string())),
    }
}
