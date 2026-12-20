# Contributing to Sonic 3D Viewer

Thanks for your interest in Sonic 3D Viewer! Contributions of every size are welcome — bug reports, new file formats, platform ports, shader work, translations, docs, and tests.

> **مرحباً!** المساهمات باللغة العربية مرحب بها أيضاً — يمكنك فتح Issue أو كتابة وصف الـ Pull Request بالعربية أو الإنجليزية.

---

## Where to start

- Browse issues labeled [`good first issue`](../../issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22) — small, well-scoped tasks with pointers to the relevant code.
- Issues labeled [`help wanted`](../../issues?q=is%3Aissue+is%3Aopen+label%3A%22help+wanted%22) are bigger features where help is especially appreciated.
- Before starting on something large (a new loader, a new platform, renderer changes), **comment on the issue first** so we can agree on the approach and avoid duplicated work.
- Found a bug? Open an issue with the model file (or a link to it), your OS, GPU, and what you expected vs. what happened.

---

## Project layout

```text
crates/
  sonic-loaders/       # File format loaders → SceneData (glTF/GLB, OBJ+MTL, STL, PLY, HDR)
  sonic-core/          # wgpu renderer, WGSL shaders, camera, picking, animation
    src/shaders/       # pbr.wgsl, shadow.wgsl, grid.wgsl, lines.wgsl
    tests/             # Integration tests (no GPU required)
  sonic-android-ffi/   # JNI bridge for the Android app (excluded from the workspace)
apps/
  desktop/             # Desktop app: winit + egui HUD, i18n, MCP server, IPC
  android/             # Android app (Kotlin + Jetpack Compose)
```

Good entry points:

| You want to… | Look at |
| --- | --- |
| Add a file format | `crates/sonic-loaders/src/lib.rs` (`load_scene_from_path` / `load_scene_from_bytes`) and an existing loader such as `stl_loader.rs` |
| Change rendering / add a render mode | `crates/sonic-core/src/renderer.rs`, `crates/sonic-core/src/shaders/pbr.wgsl` |
| Change the UI | `apps/desktop/src/hud.rs`, `apps/desktop/src/theme.rs` |
| Touch translations / RTL | `apps/desktop/src/i18n.rs` |
| Add an MCP tool | `apps/desktop/src/mcp.rs`, `apps/desktop/src/ipc.rs` |

---

## Building

### Requirements

- Rust **stable** (latest), installed via [rustup](https://rustup.rs/)
- **Windows 10/11** is currently the primary desktop platform (DirectX 12).
- Linux and macOS desktop support is not finished yet — see the open issues if you want to help with it.

### Desktop

```powershell
# Debug build + run
cargo run -p sonic-viewer-desktop

# Open a model directly
cargo run -p sonic-viewer-desktop -- path\to\model.glb

# Optimized release build
cargo build --release -p sonic-viewer-desktop
```

### Android

See [Building for Android](README.md#building-for-android) in the README.

---

## Before you open a pull request

Please run these from the repository root:

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

- `sonic-loaders` and the `sonic-core` tests do **not** need a GPU — please add tests there when you add or fix a loader.
- If your change affects what's on screen, include a **before/after screenshot** in the PR.
- If it affects performance (load time, RAM, FPS), include numbers and the model you measured with.

---

## Pull request guidelines

1. Fork the repo and create a branch from `main` (e.g. `feat/3mf-loader`, `fix/obj-mtl-path`).
2. Keep PRs **focused** — one feature or fix per PR. Small PRs get reviewed faster.
3. Write a clear description: *what* changed, *why*, and *how you tested it*. Link the issue (`Closes #12`).
4. Keep the project's goals in mind:
   - **Lightweight** — avoid adding heavy dependencies; mention binary-size impact for new crates.
   - **Fast** — loaders run in parallel with `rayon`; avoid regressions on large models.
   - **Bilingual** — every new user-facing string needs both English and Arabic (if you don't speak Arabic, add the English and mention it in the PR — the maintainer will add the translation).
5. Be patient and kind in reviews. Feedback is about the code, never the person.

---

## Commit messages

Short, imperative, and descriptive is enough:

```text
Add 3MF loader
Fix OBJ textures with relative MTL paths
Add French translation
```

---

## Licensing

Sonic 3D Viewer is released under the [MIT License](LICENSE). By submitting a contribution you agree that it is licensed under the same terms.

---

## Code of conduct

Be respectful, welcoming, and constructive. Harassment or discrimination of any kind is not tolerated in issues, PRs, or discussions.
