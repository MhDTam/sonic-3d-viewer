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
            res.set("CompanyName", "MOHAMMED RAZOOQI");
            res.set("LegalCopyright", "Copyright (c) 2026 MOHAMMED RAZOOQI. All rights reserved.");
            let _ = res.compile();
        }
    }
}
