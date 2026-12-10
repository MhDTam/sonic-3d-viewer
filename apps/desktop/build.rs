fn main() {
    #[cfg(windows)]
    {
        let icon_path = std::path::Path::new("../../assets/icon.ico");
        println!("cargo:rerun-if-changed=../../assets/icon.ico");
        if icon_path.exists() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon(icon_path.to_str().unwrap_or("../../assets/icon.ico"));
            res.set("ProductName", "3D Sonic Viewer");
            res.set("FileDescription", "Ultra-Lightweight Rust 3D Model Viewer");
            res.set("OriginalFilename", "3d-sonic-viewer.exe");
            let _ = res.compile();
        }
    }
}
