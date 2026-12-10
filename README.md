<div align="center">

<img src="assets/logo.png" alt="Sonic 3D Viewer Logo" width="112" />

# Sonic 3D Viewer

**Ultra-lightweight, fast, physically accurate 3D model viewer written in Rust (`wgpu` + WGSL).**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Built%20with-Rust-orange.svg)](https://www.rust-lang.org/)
[![Platform: Windows & Android](https://img.shields.io/badge/Platform-Windows%20%7C%20Android-2563EB.svg)](#quick-start-windows)

<br />

<img src="docs/screenshots/viewer-dark.png" alt="Sonic 3D Viewer — Dark Studio PBR Inspection" width="100%" />

</div>

---

## Screenshots

| Technical Wireframe Mode (Dark) | Arabic RTL & Semi-Light Theme |
| :---: | :---: |
| ![Technical Wireframe Mode](docs/screenshots/viewer-wireframe.png) | ![Arabic RTL & Semi-Light Theme](docs/screenshots/viewer-arabic-semilight.png) |

| Visual Recent Files 3D Gallery (Dark — Arabic) | Visual Recent Files 3D Gallery (Semi-Light — English) |
| :---: | :---: |
| ![Welcome Gallery Dark](docs/screenshots/welcome-gallery-dark.png) | ![Welcome Gallery Semi-Light](docs/screenshots/welcome-gallery-semilight.png) |

---

## Highlights

- **Ultra-Lightweight Native Footprint:** ~**5.5 MB** standalone Windows executable, **~15–26 MB RAM** at idle (and **~29–42 MB RAM** even while actively orbiting a 1,000,000-triangle model), **0% CPU & 0% GPU** at idle.
- **Fast Multi-Threaded Loading:** Parallel `rayon` glTF/GLB decoding, fast box-filter texture downscaling, and O(N) Lengyel tangent computation load 1M-triangle `.glb` models in ~**0.18s** and 2M-triangle models in ~**0.43s**.
- **Supported Formats:** `.glb`, `.gltf` 2.0 (metallic-roughness PBR, normal/AO/emissive maps, scene hierarchy, animations), `.obj` + `.mtl`, `.stl` (ASCII & Binary), `.ply`, and custom `.hdr` studio environments.
- **PBR & Diagnostic Render Modes:** `Lit PBR`, `Clay Matcap`, `Wireframe`, `Unlit`, `World Normals`, `Metallic`, `Roughness`, and `Ambient Occlusion`.
- **Modern Studio Interface:**
  - Dedicated frameless custom title bar matching **Dark** (default) and eye-friendly **Semi-Light** themes with zero white startup flash.
  - Full **English & Arabic (RTL)** bilingual UI with contextual Arabic shaping.
  - Visual **Recent Files 3D Thumbnail Gallery** with automatic PBR preview capture and one-click single or bulk deletion.
  - Interactive 3D orientation compass, click-to-select & isolate scene inspector, dashed 3D bounding box with projected `W / H / D` dimensions, infinite anti-aliased ground grid, soft PCF contact shadows, and `1x` / `2x` PNG screenshot export (with optional transparency).
  - High-precision frame rate limiter (`30` / `60` / `120` / native `VSync`).
  - Native Windows **Open With** integration with custom file-association icons.
- **Cross-Platform Shared Engine:** Companion Android app (`apps/android`, Kotlin + Jetpack Compose Material 3) backed by the exact same Rust `sonic-core` renderer via JNI (`crates/sonic-android-ffi`).

---

## Measured Performance (Windows, DX12)

| Scenario | RAM | CPU | GPU (3D) | Load Time |
| --- | --- | --- | --- | --- |
| Welcome Gallery (Idle) | ~15–26 MB | 0% | 0% | Instant |
| 100K Triangles (Active @ 60 FPS) | ~29 MB | ~1.2% | ~4% | 4.4 ms |
| 1M Triangles (40.6 MB `.glb` @ 60 FPS) | ~34–42 MB | ~0.8% | ~5% | 0.18 s |
| 1M Triangles (Active @ 144 Hz VSync) | ~42 MB | < 1% | ~12% | 0.18 s |
| 2M Triangles (77.4 MB `.glb`) | — | — | — | 0.43 s |

---

## Quick Start (Windows)

Download the prebuilt binary from the [Releases](../../releases) page, or build from source with Rust:

```powershell
# Build optimized release binary
cargo build --release -p sonic-viewer-desktop

# Launch Sonic 3D Viewer
.\target\release\3d-sonic-viewer.exe

# Or open a 3D file directly from the command line
.\target\release\3d-sonic-viewer.exe path\to\model.glb

# Register Windows "Open With" & custom file icons (no Admin required)
.\target\release\3d-sonic-viewer.exe --register-open-with
```

### Controls & Shortcuts

| Input | Action |
| --- | --- |
| **Left Drag** | Orbit camera |
| **Right / Middle / Shift + Left Drag** | Pan camera |
| **Scroll Wheel** | Smooth zoom |
| **`W` `A` `S` `D` + `Q` `E`** | Horizontal walk / strafe + vertical up/down (`Shift` for fast) |
| **Click / Double-Click** | Select mesh part / Focus camera on part |
| **Drag & Drop** | Open any `.glb`, `.gltf`, `.obj`, `.stl`, `.ply`, or `.hdr` |
| **`R`** / **`F`** | Reset camera / Focus selected or scene |
| **`Tab`** or **`H`** | Hide All (pure viewport mode, hides all UI & overlays) |
| **`Z`** / **`G`** / **`B`** | Toggle Wireframe / Ground Grid / Bounding Box |
| **`Space`** | Play / Pause animation |
| **`1` – `7`** | Camera presets (Front, Back, Right, Left, Top, Bottom, Iso) |
| **`Ctrl+O`** / **`Ctrl+Delete`** | Open file / Clear workspace |

---

## Workspace Architecture

```text
├── crates/
│   ├── sonic-loaders/      # Parallel glTF/GLB, OBJ+MTL, STL, PLY, HDR loaders
│   ├── sonic-core/         # Shared wgpu + WGSL PBR engine, shadows, grid, picking, camera
│   └── sonic-android-ffi/  # JNI + ANativeWindow bridge for Android
├── apps/
│   ├── desktop/            # Windows native desktop app (winit + custom egui HUD)
│   └── android/            # Android companion app (Kotlin + Jetpack Compose M3)
└── assets/                 # Crystal-titanium logo & multi-resolution Windows .ico
```

---

## Building for Android

Install the **Android NDK**, add Rust Android targets, and install `cargo-ndk`:

```powershell
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-ndk
.\build-android.ps1
```

Then open `apps/android` in Android Studio or run `.\gradlew assembleRelease` inside `apps/android`.

---

## License

Released under the [MIT License](LICENSE).
