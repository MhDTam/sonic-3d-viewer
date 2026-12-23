#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod fonts;
mod gizmo;
mod hud;
mod i18n;
mod ipc;
mod mcp;
mod recent;
mod theme;
mod updater;
mod win_integration;

use fonts::{configure_fonts, load_logo_texture, load_window_icon};
use hud::{draw_hud, HudState, UiAction};
use i18n::Language;
use ipc::{
    build_scene_summary, execute_capture_image, parse_camera_preset, parse_projection,
    parse_render_mode, parse_studio_preset, parse_theme, start_live_ipc_server, IpcCommand,
    IpcResponse, LiveIpcRequest, LiveIpcServerGuard,
};
use recent::AppPrefs;
use sonic_core::{
    create_demo_robotic_arm_scene, CameraPreset, FrameRateLimit, RenderMode, SonicEngine, ThemeMode,
};
use sonic_loaders::{
    hdr_loader, is_hdr_path, load_scene_from_path, supported_model_extensions, HdrImage, SceneData,
};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use win_integration::{
    apply_windows_dwm_style, pace_until, register_open_with, trim_unused_working_set,
    unregister_open_with, HighResTimerGuard,
};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{CursorIcon, ResizeDirection, Window, WindowId};

enum AsyncLoadResult {
    Scene(PathBuf, Result<SceneData, String>, f32),
    Hdr(Result<HdrImage, String>),
    ThumbScene(PathBuf, Result<SceneData, String>),
    Ipc(LiveIpcRequest),
    Update(updater::UpdateEvent),
}

struct DesktopApp {
    initial_path: Option<PathBuf>,
    smoke_render_dir: Option<PathBuf>,
    bench_frames: Option<u32>,
    bench_fps_override: Option<FrameRateLimit>,
    bench_rendered: u32,
    bench_start: Instant,
    bench_dt_ms: Vec<f32>,

    window: Option<Arc<Window>>,
    engine: Option<SonicEngine>,
    egui_ctx: egui::Context,
    egui_state: Option<egui_winit::State>,
    egui_renderer: Option<egui_wgpu::Renderer>,
    logo_texture: Option<egui::TextureHandle>,

    hud: HudState,
    prefs: AppPrefs,

    // Input, WASD movement & frameless resize state
    modifiers: ModifiersState,
    held_keys: HashSet<KeyCode>,
    left_down: bool,
    middle_down: bool,
    right_down: bool,
    in_edge_resize_cursor: bool,
    last_cursor: Option<(f64, f64)>,
    press_pos: Option<(f64, f64)>,
    last_click_time: Instant,

    // Timing & Async loading
    last_frame: Instant,
    next_frame_at: Option<Instant>,
    pending_redraw: bool,
    frame_times: VecDeque<Instant>,
    fps_smooth: f32,
    egui_repaint_at: Option<Instant>,
    window_revealed: bool,
    trimmed_init_memory: bool,
    pending_thumb_paths: VecDeque<PathBuf>,
    thumb_job_active: bool,
    _ipc_guard: Option<LiveIpcServerGuard>,
    updater: updater::UpdaterHandle,
    proxy: EventLoopProxy<AsyncLoadResult>,
}

impl DesktopApp {
    fn new(
        initial_path: Option<PathBuf>,
        smoke_render_dir: Option<PathBuf>,
        bench_frames: Option<u32>,
        bench_fps_override: Option<FrameRateLimit>,
        proxy: EventLoopProxy<AsyncLoadResult>,
    ) -> Self {
        let prefs = AppPrefs::load();
        let hud = HudState {
            language: prefs.language,
            ..Default::default()
        };

        let updater = updater::UpdaterHandle::new();
        if smoke_render_dir.is_none() && bench_frames.is_none() && !updater::is_msix_packaged() {
            let p_upd = proxy.clone();
            updater.check_async(4, move |ev| {
                let _ = p_upd.send_event(AsyncLoadResult::Update(ev));
            });
        }
        Self {
            initial_path,
            smoke_render_dir,
            bench_frames,
            bench_fps_override,
            bench_rendered: 0,
            bench_start: Instant::now(),
            bench_dt_ms: Vec::new(),
            window: None,
            engine: None,
            egui_ctx: egui::Context::default(),
            egui_state: None,
            egui_renderer: None,
            logo_texture: None,
            hud,
            prefs,
            modifiers: ModifiersState::empty(),
            held_keys: HashSet::new(),
            left_down: false,
            middle_down: false,
            right_down: false,
            in_edge_resize_cursor: false,
            last_cursor: None,
            press_pos: None,
            last_click_time: Instant::now(),
            last_frame: Instant::now(),
            next_frame_at: None,
            pending_redraw: false,
            frame_times: VecDeque::with_capacity(96),
            fps_smooth: 60.0,
            egui_repaint_at: None,
            window_revealed: false,
            trimmed_init_memory: false,
            pending_thumb_paths: VecDeque::new(),
            thumb_job_active: false,
            _ipc_guard: None,
            updater,
            proxy,
        }
    }

    fn install_thumb_texture(&mut self, path: &Path, png_bytes: &[u8]) {
        if let Ok(img) = image::load_from_memory(png_bytes) {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let color_image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            let name = format!("thumb_{}", path.display());
            let tex = self
                .egui_ctx
                .load_texture(name, color_image, egui::TextureOptions::LINEAR);
            self.hud.recent_thumbs.insert(path.to_path_buf(), tex);
        }
    }

    fn load_cached_recent_thumbs(&mut self) {
        self.pending_thumb_paths.clear();
        let paths = self.prefs.paths.clone();
        for path in paths {
            if let Some(thumb_file) = AppPrefs::thumb_path_for(&path) {
                if let Ok(bytes) = std::fs::read(&thumb_file) {
                    self.install_thumb_texture(&path, &bytes);
                    continue;
                }
            }
            if path.exists() {
                self.pending_thumb_paths.push_back(path);
            }
        }
    }

    fn kick_next_thumb_job(&mut self) {
        if self.thumb_job_active
            || self.hud.loading_label.is_some()
            || self.smoke_render_dir.is_some()
            || self.bench_frames.is_some()
            || self.initial_path.is_some()
        {
            return;
        }
        let is_empty = self.engine.as_ref().map(|e| e.is_empty()).unwrap_or(false);
        if !is_empty {
            return;
        }
        while let Some(path) = self.pending_thumb_paths.pop_front() {
            if !self.prefs.paths.contains(&path) || self.hud.recent_thumbs.contains_key(&path) {
                continue;
            }
            if !path.exists() {
                continue;
            }
            self.thumb_job_active = true;
            let proxy = self.proxy.clone();
            std::thread::spawn(move || {
                let res = load_scene_from_path(&path).map_err(|e| e.to_string());
                let _ = proxy.send_event(AsyncLoadResult::ThumbScene(path, res));
            });
            break;
        }
    }

    fn edge_resize_direction(&self, x: f64, y: f64) -> Option<ResizeDirection> {
        let w = self.window.as_ref()?;
        if w.is_maximized() {
            return None;
        }
        let sz = w.inner_size();
        let scale = w.scale_factor();
        let width = sz.width as f64;
        let height = sz.height as f64;
        let margin = 6.0 * scale;
        let top_margin = 4.0 * scale;

        // Never hijack clicks over the top-right Minimize / Maximize / Close titlebar buttons
        if y >= top_margin && y < 34.0 * scale && x >= width - 134.0 * scale {
            return None;
        }

        let left = x < margin;
        let right = x >= width - margin;
        let top = y < top_margin;
        let bottom = y >= height - margin;

        match (left, right, top, bottom) {
            (true, _, true, _) => Some(ResizeDirection::NorthWest),
            (_, true, true, _) => Some(ResizeDirection::NorthEast),
            (true, _, _, true) => Some(ResizeDirection::SouthWest),
            (_, true, _, true) => Some(ResizeDirection::SouthEast),
            (true, _, _, _) => Some(ResizeDirection::West),
            (_, true, _, _) => Some(ResizeDirection::East),
            (_, _, true, _) => Some(ResizeDirection::North),
            (_, _, _, true) => Some(ResizeDirection::South),
            _ => None,
        }
    }

    fn has_active_wasd(&self) -> bool {
        if self.egui_ctx.wants_keyboard_input() {
            return false;
        }
        [
            KeyCode::KeyW,
            KeyCode::KeyA,
            KeyCode::KeyS,
            KeyCode::KeyD,
            KeyCode::KeyQ,
            KeyCode::KeyE,
        ]
        .iter()
        .any(|k| self.held_keys.contains(k))
    }

    fn apply_wasd_movement(&mut self, dt: f32) -> bool {
        if !self.has_active_wasd() {
            return false;
        }
        let fwd = (if self.held_keys.contains(&KeyCode::KeyW) { 1.0 } else { 0.0 })
            - (if self.held_keys.contains(&KeyCode::KeyS) { 1.0 } else { 0.0 });
        let right = (if self.held_keys.contains(&KeyCode::KeyD) { 1.0 } else { 0.0 })
            - (if self.held_keys.contains(&KeyCode::KeyA) { 1.0 } else { 0.0 });
        let up = (if self.held_keys.contains(&KeyCode::KeyE) { 1.0 } else { 0.0 })
            - (if self.held_keys.contains(&KeyCode::KeyQ) { 1.0 } else { 0.0 });

        if let Some(engine) = &mut self.engine {
            engine.camera.move_local(
                fwd,
                right,
                up,
                dt,
                self.modifiers.shift_key(),
            );
            engine.mark_dirty();
            return true;
        }
        false
    }

    fn start_async_load(&mut self, path: PathBuf) {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("file")
            .to_string();

        if is_hdr_path(&path) {
            self.hud.loading_label = Some(match self.hud.language {
                Language::English => format!("Loading HDR studio: {name}..."),
                Language::Arabic => format!("جارٍ تحميل بيئة الإضاءة: {name}..."),
            });
            let proxy = self.proxy.clone();
            std::thread::spawn(move || {
                let res = hdr_loader::load_hdr_from_path(&path).map_err(|e| e.to_string());
                let _ = proxy.send_event(AsyncLoadResult::Hdr(res));
            });
        } else {
            self.hud.loading_label = Some(match self.hud.language {
                Language::English => format!("Loading 3D model: {name}..."),
                Language::Arabic => format!("جارٍ تحميل النموذج: {name}..."),
            });
            let proxy = self.proxy.clone();
            std::thread::spawn(move || {
                let t0 = Instant::now();
                let res = load_scene_from_path(&path).map_err(|e| e.to_string());
                let secs = t0.elapsed().as_secs_f32();
                let _ = proxy.send_event(AsyncLoadResult::Scene(path, res, secs));
            });
        }
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn handle_async_result(&mut self, msg: AsyncLoadResult) {
        match msg {
            AsyncLoadResult::Scene(path, Ok(scene), load_secs) => {
                self.hud.loading_label = None;
                self.next_frame_at = None;
                let count = scene.nodes.len();
                let label = scene.name.clone();
                let t_gpu = Instant::now();
                let mut thumb_png = None;
                if let Some(engine) = &mut self.engine {
                    engine.set_scene(scene);
                    engine.update(1.0 / 60.0);
                    thumb_png = engine.capture_thumbnail_png(320, 180).ok();
                }
                let total_secs = load_secs + t_gpu.elapsed().as_secs_f32();
                self.hud.expand_all_nodes(count);
                self.hud.show_left_panel = true;
                self.hud.show_right_panel = true;
                self.prefs.push_recent(&path);
                if let Some(png) = thumb_png {
                    let _ = AppPrefs::save_thumbnail(&path, &png);
                    self.install_thumb_texture(&path, &png);
                }
                trim_unused_working_set();
                let toast = match self.hud.language {
                    Language::English => format!("Loaded {label} ({total_secs:.2}s)"),
                    Language::Arabic => format!("تم تحميل {label} ({total_secs:.2}s)"),
                };
                self.hud.set_toast(toast, false);
                if let Some(w) = &self.window {
                    w.set_title(&format!("3D Sonic Viewer — {label}"));
                    w.request_redraw();
                }
            }
            AsyncLoadResult::Update(ev) => {
                match ev {
                    updater::UpdateEvent::Checking => {
                        let msg = match self.hud.language {
                            Language::English => "Checking for updates...",
                            Language::Arabic => "جاري التحقق من التحديثات...",
                        };
                        self.hud.set_toast(msg, false);
                    }
                    updater::UpdateEvent::UpToDate { silent } => {
                        self.hud.update_available = None;
                        self.hud.update_progress = None;
                        if !silent {
                            let msg = match self.hud.language {
                                Language::English => "You are on the latest version!",
                                Language::Arabic => "أنت تستخدم أحدث إصدار!",
                            };
                            self.hud.set_toast(msg, false);
                        }
                    }
                    updater::UpdateEvent::Available(info) => {
                        self.hud.update_available = Some(info);
                        self.hud.update_dismissed = false;
                        self.hud.update_progress = None;
                    }
                    updater::UpdateEvent::Progress(f) => {
                        self.hud.update_progress = Some(f);
                    }
                    updater::UpdateEvent::Installing => {
                        self.hud.update_installing = true;
                        std::process::exit(0);
                    }
                    updater::UpdateEvent::Error(e) => {
                        self.hud.update_progress = None;
                        self.hud.update_installing = false;
                        self.hud.set_toast(format!("Update check: {e}"), true);
                    }
                }
                self.pending_redraw = true;
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            AsyncLoadResult::Scene(_, Err(err), _) => {
                self.hud.loading_label = None;
                self.next_frame_at = None;
                self.hud.set_toast(format!("Load failed: {err}"), true);
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            AsyncLoadResult::Hdr(Ok(hdr)) => {
                self.hud.loading_label = None;
                self.next_frame_at = None;
                let label = hdr.name.clone();
                if let Some(engine) = &mut self.engine {
                    engine.set_hdr_environment(hdr);
                }
                let toast = match self.hud.language {
                    Language::English => format!("Applied HDR environment: {label}"),
                    Language::Arabic => format!("تم تطبيق بيئة الإضاءة: {label}"),
                };
                self.hud.set_toast(toast, false);
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            AsyncLoadResult::Hdr(Err(err)) => {
                self.hud.loading_label = None;
                self.next_frame_at = None;
                self.hud.set_toast(format!("HDR error: {err}"), true);
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            AsyncLoadResult::ThumbScene(path, res) => {
                self.thumb_job_active = false;
                let can_render = self.hud.loading_label.is_none()
                    && self.prefs.paths.contains(&path)
                    && self.engine.as_ref().map(|e| e.is_empty()).unwrap_or(false);
                if can_render {
                    if let Ok(scene) = res {
                        let mut thumb_png = None;
                        if let Some(engine) = &mut self.engine {
                            engine.set_scene(scene);
                            engine.update(1.0 / 60.0);
                            thumb_png = engine.capture_thumbnail_png(320, 180).ok();
                            engine.clear_scene();
                        }
                        if let Some(png) = thumb_png {
                            let _ = AppPrefs::save_thumbnail(&path, &png);
                            self.install_thumb_texture(&path, &png);
                        }
                        trim_unused_working_set();
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }
                }
                self.kick_next_thumb_job();
            }
            AsyncLoadResult::Ipc(req) => {
                self.handle_ipc_request(req);
            }
        }
    }

    fn handle_ipc_request(&mut self, req: LiveIpcRequest) {
        let resp = match req.command {
            IpcCommand::Ping => IpcResponse::Ok {
                message: "pong".into(),
                scene: None,
                image: None,
            },
            IpcCommand::OpenModel {
                path,
                render_mode,
                theme,
                camera_preset,
                show_grid,
                show_bounding_box,
                hide_all,
            } => {
                let pb = PathBuf::from(&path);
                if !pb.exists() {
                    IpcResponse::Err {
                        error: format!("File does not exist: {path}"),
                    }
                } else if is_hdr_path(&pb) {
                    match hdr_loader::load_hdr_from_path(&pb) {
                        Ok(hdr) => {
                            let label = hdr.name.clone();
                            let summary = if let Some(engine) = &mut self.engine {
                                engine.set_hdr_environment(hdr);
                                Some(build_scene_summary(engine))
                            } else {
                                None
                            };
                            self.pending_redraw = true;
                            IpcResponse::Ok {
                                message: format!("Applied HDR environment: {label}"),
                                scene: summary.map(Box::new),
                                image: None,
                            }
                        }
                        Err(e) => IpcResponse::Err {
                            error: format!("HDR load failed: {e}"),
                        },
                    }
                } else {
                    match load_scene_from_path(&pb) {
                        Ok(scene) => {
                            let count = scene.nodes.len();
                            let label = scene.name.clone();
                            let mut thumb_png = None;
                            let summary = if let Some(engine) = &mut self.engine {
                                engine.set_scene(scene);
                                if let Some(m) = render_mode.as_deref().and_then(parse_render_mode) {
                                    engine.settings.render_mode = m;
                                }
                                if let Some(t) = theme.as_deref().and_then(parse_theme) {
                                    engine.settings.theme = t;
                                    self.prefs.theme = t;
                                    if let Some(w) = &self.window {
                                        apply_windows_dwm_style(w, t);
                                    }
                                }
                                if let Some(g) = show_grid {
                                    engine.settings.show_grid = g;
                                }
                                if let Some(b) = show_bounding_box {
                                    engine.settings.show_bounding_box = b;
                                }
                                if let Some(h) = hide_all {
                                    self.hud.hide_all = h;
                                    engine.settings.hide_all_overlays = h;
                                }
                                if let Some(p) =
                                    camera_preset.as_deref().and_then(parse_camera_preset)
                                {
                                    engine.apply_camera_preset(p);
                                    engine.snap_camera_to_goal();
                                }
                                engine.update(1.0 / 60.0);
                                thumb_png = engine.capture_thumbnail_png(320, 180).ok();
                                Some(build_scene_summary(engine))
                            } else {
                                None
                            };

                            self.hud.expand_all_nodes(count);
                            self.hud.show_left_panel = true;
                            self.hud.show_right_panel = true;
                            self.prefs.push_recent(&pb);
                            if let Some(png) = thumb_png {
                                let _ = AppPrefs::save_thumbnail(&pb, &png);
                                self.install_thumb_texture(&pb, &png);
                            }
                            trim_unused_working_set();
                            if let Some(w) = &self.window {
                                w.set_title(&format!("3D Sonic Viewer — {label}"));
                                w.set_minimized(false);
                                w.focus_window();
                            }
                            self.pending_redraw = true;
                            IpcResponse::Ok {
                                message: format!("Opened {label} in Sonic 3D Viewer"),
                                scene: summary.map(Box::new),
                                image: None,
                            }
                        }
                        Err(e) => IpcResponse::Err {
                            error: format!("Failed to load 3D model: {e}"),
                        },
                    }
                }
            }
            IpcCommand::SetCamera {
                preset,
                yaw_deg,
                pitch_deg,
                distance,
                projection,
                reset,
                focus_selected,
            } => {
                if let Some(engine) = &mut self.engine {
                    if reset {
                        engine.reset_view();
                    }
                    if focus_selected {
                        engine.focus_selected_or_all();
                    }
                    if let Some(proj) = projection.as_deref().and_then(parse_projection) {
                        engine.settings.projection = proj;
                        engine.camera.projection = proj;
                    }
                    if let Some(p) = preset.as_deref().and_then(parse_camera_preset) {
                        engine.apply_camera_preset(p);
                    }
                    if let Some(y) = yaw_deg {
                        engine.camera.yaw_goal = y.to_radians();
                    }
                    if let Some(p) = pitch_deg {
                        engine.camera.pitch_goal = p.clamp(-88.0, 88.0).to_radians();
                    }
                    if let Some(d) = distance {
                        engine.camera.distance_goal = d.max(0.05);
                    }
                    engine.snap_camera_to_goal();
                    engine.update(1.0 / 60.0);
                    self.pending_redraw = true;
                    IpcResponse::Ok {
                        message: "Updated camera".into(),
                        scene: Some(Box::new(build_scene_summary(engine))),
                        image: None,
                    }
                } else {
                    IpcResponse::Err {
                        error: "Engine not initialized".into(),
                    }
                }
            }
            IpcCommand::SetViewSettings {
                render_mode,
                theme,
                show_grid,
                show_bounding_box,
                show_shadows,
                backface_culling,
                hide_all,
                studio_preset,
                exposure,
            } => {
                if let Some(engine) = &mut self.engine {
                    if let Some(m) = render_mode.as_deref().and_then(parse_render_mode) {
                        engine.settings.render_mode = m;
                    }
                    if let Some(t) = theme.as_deref().and_then(parse_theme) {
                        engine.settings.theme = t;
                        self.prefs.theme = t;
                        if let Some(w) = &self.window {
                            apply_windows_dwm_style(w, t);
                        }
                    }
                    if let Some(g) = show_grid {
                        engine.settings.show_grid = g;
                    }
                    if let Some(b) = show_bounding_box {
                        engine.settings.show_bounding_box = b;
                    }
                    if let Some(s) = show_shadows {
                        engine.settings.show_shadows = s;
                        engine.invalidate_shadows();
                    }
                    if let Some(c) = backface_culling {
                        engine.settings.backface_culling = c;
                    }
                    if let Some(h) = hide_all {
                        self.hud.hide_all = h;
                        engine.settings.hide_all_overlays = h;
                    }
                    if let Some(sp) = studio_preset.as_deref().and_then(parse_studio_preset) {
                        engine.settings.studio_preset = sp;
                    }
                    if let Some(exp) = exposure {
                        engine.settings.exposure = exp.clamp(0.2, 3.0);
                    }
                    engine.mark_dirty();
                    self.pending_redraw = true;
                    IpcResponse::Ok {
                        message: "Updated view settings".into(),
                        scene: Some(Box::new(build_scene_summary(engine))),
                        image: None,
                    }
                } else {
                    IpcResponse::Err {
                        error: "Engine not initialized".into(),
                    }
                }
            }
            IpcCommand::SelectNode {
                query,
                index,
                isolate,
                clear,
            } => {
                if let Some(engine) = &mut self.engine {
                    if clear {
                        engine.isolated_node = None;
                        engine.select_node(None);
                        engine.recompute_effective_visibility();
                        engine.invalidate_shadows();
                        self.pending_redraw = true;
                        IpcResponse::Ok {
                            message: "Cleared selection".into(),
                            scene: Some(Box::new(build_scene_summary(engine))),
                            image: None,
                        }
                    } else {
                        let found_id = index.filter(|&i| i < engine.scene.nodes.len()).or_else(
                            || {
                                let q = query.as_deref()?.to_lowercase();
                                engine
                                    .scene
                                    .nodes
                                    .iter()
                                    .find(|n| n.name.to_lowercase().contains(&q))
                                    .map(|n| n.id)
                            },
                        );
                        if let Some(id) = found_id {
                            if isolate {
                                engine.isolated_node = None;
                                engine.toggle_isolate_node(id);
                            } else {
                                engine.select_node(Some(id));
                            }
                            self.pending_redraw = true;
                            IpcResponse::Ok {
                                message: format!("Selected node #{id}"),
                                scene: Some(Box::new(build_scene_summary(engine))),
                                image: None,
                            }
                        } else {
                            IpcResponse::Err {
                                error: "No matching node found".into(),
                            }
                        }
                    }
                } else {
                    IpcResponse::Err {
                        error: "Engine not initialized".into(),
                    }
                }
            }
            IpcCommand::InspectScene => {
                if let Some(engine) = &self.engine {
                    IpcResponse::Ok {
                        message: "Scene inspected".into(),
                        scene: Some(Box::new(build_scene_summary(engine))),
                        image: None,
                    }
                } else {
                    IpcResponse::Err {
                        error: "Engine not initialized".into(),
                    }
                }
            }
            IpcCommand::CaptureImage {
                preset,
                yaw_deg,
                pitch_deg,
                width,
                height,
                four_view,
                transparent,
                render_mode,
                theme,
                show_grid,
                show_bounding_box,
                save_path,
            } => {
                if let Some(engine) = &mut self.engine {
                    match execute_capture_image(
                        engine,
                        preset.as_deref(),
                        yaw_deg,
                        pitch_deg,
                        width,
                        height,
                        four_view,
                        transparent,
                        render_mode.as_deref(),
                        theme.as_deref(),
                        show_grid,
                        show_bounding_box,
                        save_path.as_deref(),
                    ) {
                        Ok(img) => {
                            self.pending_redraw = true;
                            IpcResponse::Ok {
                                message: format!("Captured image to {}", img.saved_path),
                                scene: None,
                                image: Some(Box::new(img)),
                            }
                        }
                        Err(e) => IpcResponse::Err { error: e },
                    }
                } else {
                    IpcResponse::Err {
                        error: "Engine not initialized".into(),
                    }
                }
            }
            IpcCommand::ClearScene => {
                if let Some(engine) = &mut self.engine {
                    engine.clear_scene();
                }
                self.hud.expanded_nodes.clear();
                self.hud.search_query.clear();
                self.hud.show_left_panel = false;
                self.hud.show_right_panel = false;
                trim_unused_working_set();
                if let Some(w) = &self.window {
                    w.set_title("3D Sonic Viewer");
                }
                self.pending_redraw = true;
                IpcResponse::Ok {
                    message: "Cleared workspace".into(),
                    scene: None,
                    image: None,
                }
            }
        };
        let _ = req.reply_tx.send(resp);
    }

    fn handle_ui_actions(&mut self, actions: Vec<UiAction>, event_loop: &ActiveEventLoop) {
        for action in actions {
            match action {
                UiAction::WindowDrag => {
                    self.left_down = false;
                    self.press_pos = None;
                    if let Some(w) = &self.window {
                        let _ = w.drag_window();
                    }
                }
                UiAction::WindowMinimize => {
                    if let Some(w) = &self.window {
                        w.set_minimized(true);
                    }
                }
                UiAction::WindowToggleMaximize => {
                    if let Some(w) = &self.window {
                        let next = !w.is_maximized();
                        w.set_maximized(next);
                        self.hud.is_maximized = next;
                        w.request_redraw();
                    }
                }
                UiAction::WindowClose => {
                    event_loop.exit();
                }
                UiAction::OpenModelDialog => {
                    let file = rfd::FileDialog::new()
                        .add_filter("3D Models", supported_model_extensions())
                        .add_filter("HDR Environment", &["hdr"])
                        .pick_file();
                    if let Some(path) = file {
                        self.start_async_load(path);
                    }
                }
                UiAction::OpenHdrDialog => {
                    let file = rfd::FileDialog::new()
                        .add_filter("HDR Environment", &["hdr"])
                        .pick_file();
                    if let Some(path) = file {
                        self.start_async_load(path);
                    }
                }
                UiAction::LoadModelPath(path) => {
                    self.start_async_load(path);
                }
                UiAction::RemoveRecent(path) => {
                    let name = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("file")
                        .to_string();
                    self.prefs.remove_recent(&path);
                    self.hud.recent_thumbs.remove(&path);
                    self.pending_thumb_paths.retain(|p| p != &path);
                    let msg = match self.hud.language {
                        Language::English => format!("Removed {name} from recents"),
                        Language::Arabic => format!("تم حذف {name} من الملفات الأخيرة"),
                    };
                    self.hud.set_toast(msg, false);
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                UiAction::ClearAllRecents => {
                    self.prefs.clear_recents();
                    self.hud.recent_thumbs.clear();
                    self.pending_thumb_paths.clear();
                    let msg = match self.hud.language {
                        Language::English => "Cleared all recent files",
                        Language::Arabic => "تم حذف جميع الملفات الأخيرة",
                    };
                    self.hud.set_toast(msg, false);
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                UiAction::ClearScene => {
                    if let Some(engine) = &mut self.engine {
                        engine.clear_scene();
                    }
                    self.hud.expanded_nodes.clear();
                    self.hud.search_query.clear();
                    self.hud.show_left_panel = false;
                    self.hud.show_right_panel = false;
                    trim_unused_working_set();
                    self.kick_next_thumb_job();
                    let msg = match self.hud.language {
                        Language::English => "Cleared workspace",
                        Language::Arabic => "تم مسح مساحة العرض",
                    };
                    self.hud.set_toast(msg, false);
                    if let Some(w) = &self.window {
                        w.set_title("3D Sonic Viewer");
                    }
                }
                UiAction::ToggleLanguage => {
                    self.hud.language = self.hud.language.toggle();
                    self.prefs.language = self.hud.language;
                    self.prefs.save();
                    if let Some(engine) = &mut self.engine {
                        engine.mark_dirty();
                    }
                }
                UiAction::ThemeChanged(mode) => {
                    self.prefs.theme = mode;
                    self.prefs.save();
                    if let Some(w) = &self.window {
                        apply_windows_dwm_style(w, mode);
                    }
                }
                UiAction::FpsLimitChanged(limit) => {
                    self.prefs.fps_limit = limit;
                    self.prefs.save();
                    self.next_frame_at = None;
                    self.frame_times.clear();
                    self.fps_smooth = limit.target_fps().unwrap_or(60.0);
                    if let Some(engine) = &mut self.engine {
                        engine.settings.fps_limit = limit;
                        engine.mark_dirty();
                    }
                    self.pending_redraw = true;
                }
                UiAction::CheckForUpdates => {
                    let p_upd = self.proxy.clone();
                    self.updater.check_async(0, move |ev| {
                        let _ = p_upd.send_event(AsyncLoadResult::Update(ev));
                    });
                }
                UiAction::InstallUpdate(info) => {
                    let p_upd = self.proxy.clone();
                    self.updater.install_async(info, move |ev| {
                        let _ = p_upd.send_event(AsyncLoadResult::Update(ev));
                    });
                }
                UiAction::DismissUpdate => {
                    self.hud.update_dismissed = true;
                }
                UiAction::CopyMcpConfig => {
                    let exe = std::env::current_exe()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|_| "3d-sonic-viewer.exe".into());
                    let cfg = serde_json::json!({
                        "mcpServers": {
                            "sonic-3d-viewer": {
                                "command": exe,
                                "args": ["--mcp"]
                            }
                        }
                    });
                    let json = serde_json::to_string_pretty(&cfg).unwrap_or_default();
                    self.egui_ctx.copy_text(json);
                    let msg = match self.hud.language {
                        Language::English => "Copied MCP AI server config JSON to clipboard!",
                        Language::Arabic => "تم نسخ إعداد ربط MCP للذكاء الاصطناعي إلى الحافظة!",
                    };
                    self.hud.set_toast(msg, false);
                }
                UiAction::RegisterOpenWith => match register_open_with() {
                    Ok(_) => {
                        self.hud.open_with_registered = true;
                        let msg = match self.hud.language {
                            Language::English => "Registered 'Open with 3D Sonic Viewer' in Windows!",
                            Language::Arabic => "تم تفعيل فتح باستخدام في ويندوز بنجاح!",
                        };
                        self.hud.set_toast(msg, false);
                    }
                    Err(e) => self.hud.set_toast(e, true),
                },
                UiAction::UnregisterOpenWith => match unregister_open_with() {
                    Ok(_) => {
                        self.hud.open_with_registered = false;
                        let msg = match self.hud.language {
                            Language::English => "Removed 'Open With' Windows integration",
                            Language::Arabic => "تم إلغاء تسجيل فتح باستخدام من ويندوز",
                        };
                        self.hud.set_toast(msg, false);
                    }
                    Err(e) => self.hud.set_toast(e, true),
                },
                UiAction::CaptureScreenshot { scale, transparent } => {
                    let Some(engine) = &mut self.engine else {
                        continue;
                    };
                    let default_name = format!(
                        "{}_{}x.png",
                        engine.scene.name.replace(' ', "_"),
                        scale
                    );
                    if let Some(save_path) = rfd::FileDialog::new()
                        .add_filter("PNG Image", &["png"])
                        .set_file_name(&default_name)
                        .save_file()
                    {
                        match engine.capture_screenshot_png(scale, transparent) {
                            Ok(capture) => match std::fs::write(&save_path, capture.png) {
                                Ok(_) => {
                                    let msg = if capture.scale < scale {
                                        match self.hud.language {
                                            Language::English => format!(
                                                "Saved screenshot at {}x because {}x exceeds the texture limit: {}",
                                                capture.scale,
                                                scale,
                                                save_path.display()
                                            ),
                                            Language::Arabic => format!(
                                                "تم حفظ الصورة بدقة {}x لأن {}x يتجاوز الحد الأقصى لأبعاد الصورة: {}",
                                                capture.scale,
                                                scale,
                                                save_path.display()
                                            ),
                                        }
                                    } else {
                                        match self.hud.language {
                                            Language::English => {
                                                format!("Saved screenshot: {}", save_path.display())
                                            }
                                            Language::Arabic => {
                                                format!("تم حفظ الصورة: {}", save_path.display())
                                            }
                                        }
                                    };
                                    self.hud.set_toast(msg, false);
                                }
                                Err(e) => {
                                    self.hud.set_toast(format!("Write error: {e}"), true);
                                }
                            },
                            Err(e) => {
                                self.hud.set_toast(format!("Screenshot failed: {e}"), true);
                            }
                        }
                    }
                }
            }
        }
    }

    fn handle_shortcut(&mut self, key: KeyCode, event_loop: &ActiveEventLoop) {
        if key == KeyCode::Delete && self.modifiers.control_key() {
            self.handle_ui_actions(vec![UiAction::ClearScene], event_loop);
            return;
        }
        let Some(engine) = &mut self.engine else {
            return;
        };
        match key {
            KeyCode::Escape => {
                if self.hud.hide_all {
                    self.hud.hide_all = false;
                    engine.settings.hide_all_overlays = false;
                    engine.mark_dirty();
                }
            }
            KeyCode::KeyF => engine.focus_selected_or_all(),
            KeyCode::KeyR => engine.reset_view(),
            KeyCode::KeyZ => {
                engine.settings.render_mode = if engine.settings.render_mode == RenderMode::Wireframe
                {
                    RenderMode::LitPbr
                } else {
                    RenderMode::Wireframe
                };
                engine.mark_dirty();
            }
            KeyCode::KeyG => {
                engine.settings.show_grid = !engine.settings.show_grid;
                engine.mark_dirty();
            }
            KeyCode::KeyB => {
                engine.settings.show_bounding_box = !engine.settings.show_bounding_box;
                engine.mark_dirty();
            }
            KeyCode::Space => {
                if !engine.scene.animations.is_empty() {
                    engine.animation.playing = !engine.animation.playing;
                    engine.mark_dirty();
                }
            }
            KeyCode::Tab | KeyCode::KeyH => {
                self.hud.hide_all = !self.hud.hide_all;
                engine.settings.hide_all_overlays = self.hud.hide_all;
                engine.mark_dirty();
            }
            KeyCode::Digit1 => engine.apply_camera_preset(CameraPreset::Front),
            KeyCode::Digit2 => engine.apply_camera_preset(CameraPreset::Back),
            KeyCode::Digit3 => engine.apply_camera_preset(CameraPreset::Right),
            KeyCode::Digit4 => engine.apply_camera_preset(CameraPreset::Left),
            KeyCode::Digit5 => engine.apply_camera_preset(CameraPreset::Top),
            KeyCode::Digit6 => engine.apply_camera_preset(CameraPreset::Bottom),
            KeyCode::Digit7 => engine.apply_camera_preset(CameraPreset::Iso),
            _ => {}
        }
    }

    fn capture_composited_hud_png(&mut self, out_path: &std::path::Path) {
        let (Some(window), Some(engine), Some(egui_state), Some(egui_renderer)) = (
            self.window.as_ref(),
            self.engine.as_mut(),
            self.egui_state.as_mut(),
            self.egui_renderer.as_mut(),
        ) else {
            return;
        };

        let width = engine.config.width.max(64);
        let height = engine.config.height.max(64);
        let scale = window.scale_factor() as f32;

        let mut last_output = None;
        for _ in 0..2 {
            let mut raw = egui_state.take_egui_input(window);
            raw.screen_rect = Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width as f32 / scale, height as f32 / scale),
            ));
            let output = self.egui_ctx.run(raw, |ctx| {
                let _ = draw_hud(
                    ctx,
                    engine,
                    &mut self.hud,
                    &self.prefs,
                    self.logo_texture.as_ref(),
                );
            });
            for (id, delta) in &output.textures_delta.set {
                egui_renderer.update_texture(&engine.device, &engine.queue, *id, delta);
            }
            for id in &output.textures_delta.free {
                egui_renderer.free_texture(id);
            }
            last_output = Some(output);
        }
        let full_output = last_output.unwrap();
        let tris = self.egui_ctx.tessellate(full_output.shapes, scale);
        let screen_desc = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [width, height],
            pixels_per_point: scale,
        };

        let Ok(scene) = engine.capture_screenshot_png(1, false) else {
            return;
        };
        let Ok(scene_img) = image::load_from_memory(&scene.png).map(|i| i.to_rgba8()) else {
            return;
        };

        let target_tex = engine.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("HUD Composite Target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: engine.surface_format(),
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });

        let is_bgra = matches!(
            engine.surface_format(),
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        );
        let mut upload_bytes = scene_img.into_raw();
        if is_bgra {
            for px in upload_bytes.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
        }
        engine.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &target_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &upload_bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        let view = target_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = engine
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("HUD Composite Encoder"),
            });
        egui_renderer.update_buffers(&engine.device, &engine.queue, &mut encoder, &tris, &screen_desc);
        {
            let rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("HUD Composite Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            egui_renderer.render(&mut rpass.forget_lifetime(), &tris, &screen_desc);
        }

        let unpadded = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded = (unpadded + align - 1) & !(align - 1);
        let readback = engine.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("HUD Readback"),
            size: (padded * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        engine.queue.submit(std::iter::once(encoder.finish()));

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        engine.device.poll(wgpu::Maintain::Wait);
        if rx.recv().ok().and_then(|r| r.ok()).is_some() {
            let data = slice.get_mapped_range();
            let mut rgba = Vec::with_capacity((width * height * 4) as usize);
            for row in 0..height as usize {
                let start = row * padded as usize;
                let row_s = &data[start..start + unpadded as usize];
                if is_bgra {
                    for px in row_s.as_chunks::<4>().0 {
                        rgba.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
                    }
                } else {
                    rgba.extend_from_slice(row_s);
                }
            }
            drop(data);
            readback.unmap();
            if let Some(img) = image::RgbaImage::from_raw(width, height, rgba) {
                let _ = img.save(out_path);
            }
        }
    }
}

impl ApplicationHandler<AsyncLoadResult> for DesktopApp {
    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: AsyncLoadResult) {
        self.handle_async_result(event);
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        // Create frameless window hidden first -> init DX12 + DWM rounded border + render Frame 1 -> reveal with ZERO white flash!
        let mut attrs = Window::default_attributes()
            .with_title("3D Sonic Viewer")
            .with_decorations(false)
            .with_visible(false)
            .with_inner_size(LogicalSize::new(1440.0, 900.0))
            .with_min_inner_size(LogicalSize::new(860.0, 560.0));
        if let Some(icon) = load_window_icon() {
            attrs = attrs.with_window_icon(Some(icon));
        }

        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("Failed to create window"),
        );

        let scale = window.scale_factor() as f32;
        configure_fonts(&self.egui_ctx);
        self.egui_ctx.set_pixels_per_point(scale);
        self.logo_texture = load_logo_texture(&self.egui_ctx);
        self.hud.is_maximized = window.is_maximized();

        let size = window.inner_size();
        let mut engine = SonicEngine::new(window.clone(), size.width, size.height)
            .expect("Failed to initialize Sonic 3D Engine");
        engine.settings.theme = self.prefs.theme;
        engine.settings.fps_limit = self.bench_fps_override.unwrap_or(self.prefs.fps_limit);
        apply_windows_dwm_style(&window, engine.settings.theme);

        let egui_state = egui_winit::State::new(
            self.egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(scale),
            None,
            None,
        );
        let egui_renderer = egui_wgpu::Renderer::new(
            &engine.device,
            engine.surface_format(),
            None,
            1,
            false,
        );

        self.engine = Some(engine);
        self.egui_state = Some(egui_state);
        self.egui_renderer = Some(egui_renderer);
        self.window = Some(window.clone());
        self.load_cached_recent_thumbs();

        if let Some(dir) = self.smoke_render_dir.take() {
            let _ = std::fs::create_dir_all(&dir);
            // Generate missing thumbnails for existing recent files so smoke-render verifies the live gallery!
            let missing: Vec<PathBuf> = self.pending_thumb_paths.drain(..).take(6).collect();
            for p in missing {
                if let Ok(scene) = load_scene_from_path(&p) {
                    let mut thumb_png = None;
                    if let Some(e) = &mut self.engine {
                        e.set_scene(scene);
                        e.update(1.0 / 60.0);
                        thumb_png = e.capture_thumbnail_png(320, 180).ok();
                        e.clear_scene();
                    }
                    if let Some(png) = thumb_png {
                        let _ = AppPrefs::save_thumbnail(&p, &png);
                        self.install_thumb_texture(&p, &png);
                    }
                }
            }
            // 1. Default Welcome Screen with Visual Recent Gallery (Light EN + Dark AR)
            if let Some(e) = &mut self.engine {
                e.settings.theme = ThemeMode::Light;
                e.update(0.016);
            }
            self.hud.language = Language::English;
            self.capture_composited_hud_png(&dir.join("welcome_en_light.png"));

            if let Some(e) = &mut self.engine {
                e.settings.theme = ThemeMode::Dark;
                e.update(0.016);
            }
            self.hud.language = Language::Arabic;
            self.capture_composited_hud_png(&dir.join("welcome_ar_dark.png"));

            // 2. Sample model loaded + sharp panels + Hide All verification
            let demo = create_demo_robotic_arm_scene();
            let count = demo.nodes.len();
            if let Some(e) = &mut self.engine {
                e.set_scene(demo);
                e.settings.theme = ThemeMode::Light;
                e.settings.render_mode = RenderMode::LitPbr;
                e.update(0.016);
            }
            self.hud.expand_all_nodes(count);
            self.hud.show_left_panel = true;
            self.hud.show_right_panel = true;
            self.hud.language = Language::Arabic;
            self.capture_composited_hud_png(&dir.join("model_ar_light.png"));

            if let Some(e) = &mut self.engine {
                e.settings.theme = ThemeMode::Dark;
                e.settings.render_mode = RenderMode::LitPbr;
                e.stats.fps = 60.0;
                e.update(0.016);
            }
            self.hud.language = Language::English;
            self.capture_composited_hud_png(&dir.join("model_en_dark.png"));

            if let Some(e) = &mut self.engine {
                e.settings.theme = ThemeMode::Dark;
                e.settings.render_mode = RenderMode::Wireframe;
                e.stats.fps = 60.0;
                e.update(0.016);
            }
            self.capture_composited_hud_png(&dir.join("model_wireframe_dark.png"));

            self.hud.hide_all = true;
            if let Some(e) = &mut self.engine {
                e.settings.hide_all_overlays = true;
                e.update(0.016);
            }
            self.capture_composited_hud_png(&dir.join("model_hide_all.png"));

            event_loop.exit();
            return;
        }

        if self.bench_frames.is_some() {
            let scene = if let Some(path) = self.initial_path.take() {
                load_scene_from_path(&path).unwrap_or_else(|_| create_demo_robotic_arm_scene())
            } else {
                create_demo_robotic_arm_scene()
            };
            if let Some(e) = &mut self.engine {
                e.set_scene(scene);
            }
            trim_unused_working_set();
            self.bench_start = Instant::now();
        }

        if let Some(path) = self.initial_path.take() {
            self.start_async_load(path);
        }

        // Pre-render Frame 1 directly to DX12 BEFORE revealing the window -> 100% zero white flash!
        if let (Some(engine), Some(egui_state), Some(egui_renderer)) = (
            self.engine.as_mut(),
            self.egui_state.as_mut(),
            self.egui_renderer.as_mut(),
        ) {
            engine.update(1.0 / 60.0);
            let raw_input = egui_state.take_egui_input(&window);
            let full_output = self.egui_ctx.run(raw_input, |ctx| {
                let _ = draw_hud(
                    ctx,
                    engine,
                    &mut self.hud,
                    &self.prefs,
                    self.logo_texture.as_ref(),
                );
            });
            let tris = self
                .egui_ctx
                .tessellate(full_output.shapes, full_output.pixels_per_point);
            let screen_desc = egui_wgpu::ScreenDescriptor {
                size_in_pixels: [engine.config.width, engine.config.height],
                pixels_per_point: full_output.pixels_per_point,
            };
            for (id, delta) in &full_output.textures_delta.set {
                egui_renderer.update_texture(&engine.device, &engine.queue, *id, delta);
            }
            let _ = engine.render_to_surface(|device, queue, encoder, surface_view| {
                egui_renderer.update_buffers(device, queue, encoder, &tris, &screen_desc);
                let rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Initial HUD Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: surface_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                egui_renderer.render(&mut rpass.forget_lifetime(), &tris, &screen_desc);
            });
            for id in &full_output.textures_delta.free {
                egui_renderer.free_texture(id);
            }
            trim_unused_working_set();
            self.trimmed_init_memory = true;
        }
        self.window_revealed = true;
        window.set_visible(true);
        window.request_redraw();
        if self.bench_frames.is_none() {
            let proxy = self.proxy.clone();
            self._ipc_guard = start_live_ipc_server(move |req| {
                proxy
                    .send_event(AsyncLoadResult::Ipc(req))
                    .map_err(|e| format!("GUI event loop unavailable: {e}"))
            });
        }
        self.kick_next_thumb_job();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let (Some(window), Some(egui_state)) = (self.window.clone(), self.egui_state.as_mut()) else {
            return;
        };

        let is_redraw = matches!(event, WindowEvent::RedrawRequested);
        let egui_resp = egui_state.on_window_event(&window, &event);
        if !is_redraw && egui_resp.repaint {
            self.pending_redraw = true;
        }

        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
            }
            WindowEvent::Focused(false) => {
                self.held_keys.clear();
            }
            WindowEvent::Resized(new_size) => {
                self.hud.is_maximized = window.is_maximized();
                if let Some(engine) = &mut self.engine {
                    engine.resize(new_size.width, new_size.height);
                }
                self.pending_redraw = true;
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.egui_ctx.set_pixels_per_point(scale_factor as f32);
                let sz = window.inner_size();
                if let Some(engine) = &mut self.engine {
                    engine.resize(sz.width, sz.height);
                }
                self.pending_redraw = true;
            }
            WindowEvent::ModifiersChanged(m) => {
                self.modifiers = m.state();
            }
            WindowEvent::DroppedFile(path) => {
                self.start_async_load(path);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    match event.state {
                        ElementState::Pressed => {
                            self.held_keys.insert(code);
                            if !self.egui_ctx.wants_keyboard_input() {
                                if code == KeyCode::KeyO && self.modifiers.control_key() {
                                    self.handle_ui_actions(
                                        vec![UiAction::OpenModelDialog],
                                        event_loop,
                                    );
                                } else if !event.repeat {
                                    self.handle_shortcut(code, event_loop);
                                }
                                self.pending_redraw = true;
                            }
                        }
                        ElementState::Released => {
                            self.held_keys.remove(&code);
                        }
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let pointer_over_ui = self.egui_ctx.is_pointer_over_area();
                let pressed = state == ElementState::Pressed;

                if !pressed {
                    if button == MouseButton::Left && self.left_down && !pointer_over_ui {
                        if let (Some(start), Some(end)) = (self.press_pos, self.last_cursor) {
                            let moved =
                                ((end.0 - start.0).powi(2) + (end.1 - start.1).powi(2)).sqrt();
                            if moved < 5.0 {
                                let now = Instant::now();
                                let is_double =
                                    now.duration_since(self.last_click_time).as_millis() < 320;
                                self.last_click_time = now;
                                if let Some(engine) = &mut self.engine {
                                    let hit = engine.pick_at_screen(end.0 as f32, end.1 as f32);
                                    if is_double {
                                        if hit.is_some() {
                                            engine.focus_selected_or_all();
                                        } else {
                                            engine.reset_view();
                                        }
                                    }
                                }
                                self.pending_redraw = true;
                            }
                        }
                    }
                    match button {
                        MouseButton::Left => self.left_down = false,
                        MouseButton::Middle => self.middle_down = false,
                        MouseButton::Right => self.right_down = false,
                        _ => {}
                    }
                    self.press_pos = None;
                } else {
                    if button == MouseButton::Left {
                        if let Some((x, y)) = self.last_cursor {
                            if let Some(dir) = self.edge_resize_direction(x, y) {
                                self.left_down = false;
                                self.press_pos = None;
                                let _ = window.drag_resize_window(dir);
                                return;
                            }
                        }
                    }
                    if !pointer_over_ui {
                        match button {
                            MouseButton::Left => {
                                self.left_down = true;
                                self.press_pos = self.last_cursor;
                            }
                            MouseButton::Middle => self.middle_down = true,
                            MouseButton::Right => self.right_down = true,
                            _ => {}
                        }
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let cur = (position.x, position.y);

                if !self.left_down && !self.middle_down && !self.right_down {
                    if let Some(dir) = self.edge_resize_direction(cur.0, cur.1) {
                        let cursor = match dir {
                            ResizeDirection::NorthWest | ResizeDirection::SouthEast => {
                                CursorIcon::NwseResize
                            }
                            ResizeDirection::NorthEast | ResizeDirection::SouthWest => {
                                CursorIcon::NeswResize
                            }
                            ResizeDirection::East | ResizeDirection::West => CursorIcon::EwResize,
                            ResizeDirection::North | ResizeDirection::South => CursorIcon::NsResize,
                        };
                        window.set_cursor(cursor);
                        self.in_edge_resize_cursor = true;
                    } else if self.in_edge_resize_cursor {
                        window.set_cursor(CursorIcon::Default);
                        self.in_edge_resize_cursor = false;
                    }
                }

                if let Some(prev) = self.last_cursor {
                    let dx = (cur.0 - prev.0) as f32;
                    let dy = (cur.1 - prev.1) as f32;
                    if let Some(engine) = &mut self.engine {
                        let (_, h) = engine.viewport_size();
                        let panning = self.middle_down
                            || self.right_down
                            || (self.left_down && self.modifiers.shift_key());
                        if panning {
                            engine.camera.pan(dx, dy, h as f32);
                            engine.mark_dirty();
                            self.pending_redraw = true;
                        } else if self.left_down {
                            engine.camera.orbit(dx, dy);
                            engine.mark_dirty();
                            self.pending_redraw = true;
                        }
                    }
                }
                self.last_cursor = Some(cur);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if !self.egui_ctx.is_pointer_over_area() {
                    let scroll_y = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y * 1.4,
                        MouseScrollDelta::PixelDelta(pos) => (pos.y as f32) * 0.04,
                    };
                    if let Some(engine) = &mut self.engine {
                        engine.camera.zoom(scroll_y);
                        engine.mark_dirty();
                        self.pending_redraw = true;
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let raw_dt = (now - self.last_frame).as_secs_f32();
                // Clamp wake-from-idle dt to 1/60s so the very first zoom/orbit frame never jumps!
                let dt = if raw_dt > 0.1 { 1.0 / 60.0 } else { raw_dt.max(0.0005) };
                self.last_frame = now;

                // Accurate live rolling FPS counter over the last 600ms (tracks exact 30/60/120/VSync immediately)
                self.frame_times.push_back(now);
                while self
                    .frame_times
                    .front()
                    .is_some_and(|t| now.duration_since(*t) > Duration::from_millis(600))
                {
                    self.frame_times.pop_front();
                }
                if self.frame_times.len() >= 2 {
                    let span = now
                        .duration_since(*self.frame_times.front().unwrap())
                        .as_secs_f32()
                        .max(0.001);
                    self.fps_smooth = ((self.frame_times.len() - 1) as f32 / span).clamp(1.0, 240.0);
                }

                let mut ui_actions = Vec::new();
                let mut needs_more_frames =
                    self.hud.loading_label.is_some() || self.apply_wasd_movement(dt);

                if let (Some(engine), Some(egui_state), Some(egui_renderer)) = (
                    self.engine.as_mut(),
                    self.egui_state.as_mut(),
                    self.egui_renderer.as_mut(),
                ) {
                    if self.bench_frames.is_some() {
                        engine.camera.orbit(2.5, 0.0);
                        engine.mark_dirty();
                    }

                    engine.stats.fps = self.fps_smooth;
                    engine.stats.frame_time_ms = dt * 1000.0;
                    if engine.update(dt) {
                        needs_more_frames = true;
                    }

                    let raw_input = egui_state.take_egui_input(&window);
                    let full_output = self.egui_ctx.run(raw_input, |ctx| {
                        ui_actions = draw_hud(
                            ctx,
                            engine,
                            &mut self.hud,
                            &self.prefs,
                            self.logo_texture.as_ref(),
                        );
                    });

                    egui_state.handle_platform_output(&window, full_output.platform_output);
                    let tris = self
                        .egui_ctx
                        .tessellate(full_output.shapes, full_output.pixels_per_point);

                    let screen_desc = egui_wgpu::ScreenDescriptor {
                        size_in_pixels: [engine.config.width, engine.config.height],
                        pixels_per_point: full_output.pixels_per_point,
                    };

                    for (id, delta) in &full_output.textures_delta.set {
                        egui_renderer.update_texture(&engine.device, &engine.queue, *id, delta);
                    }

                    let _ = engine.render_to_surface(|device, queue, encoder, surface_view| {
                        egui_renderer.update_buffers(device, queue, encoder, &tris, &screen_desc);
                        let rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("egui HUD Pass"),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: surface_view,
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Load,
                                    store: wgpu::StoreOp::Store,
                                },
                            })],
                            depth_stencil_attachment: None,
                            timestamp_writes: None,
                            occlusion_query_set: None,
                        });
                        egui_renderer.render(&mut rpass.forget_lifetime(), &tris, &screen_desc);
                    });

                    for id in &full_output.textures_delta.free {
                        egui_renderer.free_texture(id);
                    }

                    // Reveal window ONLY after Frame 1 is fully rendered on DX12 -> ZERO white flash!
                    if !self.window_revealed {
                        self.window_revealed = true;
                        window.set_visible(true);
                    }

                    if !self.trimmed_init_memory {
                        self.trimmed_init_memory = true;
                        trim_unused_working_set();
                    }

                    if let Some(target_frames) = self.bench_frames {
                        self.bench_rendered += 1;
                        if self.bench_rendered > 2 {
                            self.bench_dt_ms.push(raw_dt * 1000.0);
                        }
                        if self.bench_rendered >= target_frames {
                            let elapsed = self.bench_start.elapsed().as_secs_f64();
                            let avg_fps = (self.bench_rendered as f64) / elapsed.max(0.0001);
                            let avg_ms = (elapsed * 1000.0) / (self.bench_rendered as f64);
                            self.bench_dt_ms.sort_by(|a, b| a.total_cmp(b));
                            let p95 = self
                                .bench_dt_ms
                                .get((self.bench_dt_ms.len() * 95) / 100)
                                .copied()
                                .unwrap_or(avg_ms as f32);
                            let _ = std::fs::write(
                                "bench_perf_out.txt",
                                format!(
                                    "tris={} | mode={:?} | frames={} | avg_fps={:.1} | hud_fps={:.1} | avg_ms={:.2} | p95_ms={:.2}",
                                    engine.stats.total_triangles,
                                    engine.settings.fps_limit,
                                    self.bench_rendered,
                                    avg_fps,
                                    self.fps_smooth,
                                    avg_ms,
                                    p95
                                ),
                            );
                            event_loop.exit();
                            return;
                        }
                        needs_more_frames = true;
                    }

                    if let Some(vo) = full_output.viewport_output.get(&egui::ViewportId::ROOT) {
                        if vo.repaint_delay.is_zero() {
                            needs_more_frames = true;
                            self.egui_repaint_at = None;
                        } else if vo.repaint_delay < std::time::Duration::from_secs(10) {
                            self.egui_repaint_at = Some(Instant::now() + vo.repaint_delay);
                        } else {
                            self.egui_repaint_at = None;
                        }
                    }

                    if engine.needs_redraw() {
                        needs_more_frames = true;
                    }
                }

                if !ui_actions.is_empty() {
                    self.handle_ui_actions(ui_actions, event_loop);
                    needs_more_frames = true;
                }

                if needs_more_frames {
                    self.pending_redraw = true;
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let active = self
            .engine
            .as_ref()
            .map(|e| e.needs_redraw())
            .unwrap_or(false)
            || self.hud.loading_label.is_some()
            || self.has_active_wasd()
            || self.bench_frames.is_some();

        let want_frame = self.pending_redraw || active;

        if want_frame {
            let frame_interval = self
                .engine
                .as_ref()
                .and_then(|e| e.settings.fps_limit.frame_duration());
            if let Some(interval) = frame_interval {
                let now = Instant::now();
                if let Some(deadline) = self.next_frame_at {
                    if now < deadline {
                        let remaining = deadline - now;
                        if remaining > Duration::from_millis(2) {
                            // Wait cleanly with 1 ms Windows timer resolution while keeping mouse/keyboard 100% responsive!
                            event_loop.set_control_flow(ControlFlow::WaitUntil(
                                deadline - Duration::from_millis(2),
                            ));
                            return;
                        }
                        // Final <= 2 ms sub-millisecond precision finish for exact 30 / 60 / 120 FPS cadence
                        pace_until(deadline);
                    }
                }
                let fire_now = Instant::now();
                self.next_frame_at = Some(match self.next_frame_at {
                    Some(d) if fire_now.duration_since(d) < interval => d + interval,
                    _ => fire_now + interval,
                });
                self.pending_redraw = false;
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
                event_loop.set_control_flow(ControlFlow::Poll);
            } else {
                self.next_frame_at = None;
                self.pending_redraw = false;
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
                event_loop.set_control_flow(ControlFlow::Poll);
            }
        } else if let Some(at) = self.egui_repaint_at {
            if Instant::now() >= at {
                self.egui_repaint_at = None;
                self.pending_redraw = true;
                event_loop.set_control_flow(ControlFlow::Poll);
            } else {
                event_loop.set_control_flow(ControlFlow::WaitUntil(at));
            }
        } else {
            // Truly idle: keep next_frame_at intact so rapid mouse resumes STILL obey the FPS cap!
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }
}

fn help_text() -> &'static str {
    "\
3D Sonic Viewer

Usage:
  3d-sonic-viewer [FILE] [OPTIONS]

Options:
  -h, --help                 Show this help and exit
  -V, --version              Print the version and exit
      --mcp                  Run the MCP stdio server
      --mcp-config           Print an MCP client configuration snippet
      --register-open-with   Register the app in the Windows Open with menu
      --unregister-open-with Remove the app from the Windows Open with menu
      --smoke-render <DIR>   Render a smoke-test image into DIR
      --bench-frames <N>     Render N frames and report timings
      --bench-fps <RATE>     Frame cap for benchmarks: 30, 60, 120, vsync
      --bench-load <FILE>    Load FILE, write timing to bench_load_out.txt, and exit

FILE is a .glb, .gltf, .obj, .stl or .ply model.
"
}

#[cfg(windows)]
fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};

    // Release builds use the `windows` subsystem, so stdout is not connected to the
    // terminal that launched the process. Attach to that console before printing.
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn attach_parent_console() {}

fn main() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    if raw_args.iter().any(|a| a == "--help" || a == "-h") {
        attach_parent_console();
        print!("{}", help_text());
        return;
    }
    if raw_args.iter().any(|a| a == "--version" || a == "-V") {
        attach_parent_console();
        println!("{}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if raw_args.iter().any(|a| a == "--mcp") {
        // MCP stdio transport owns stdout exclusively; route any diagnostic errors to stderr only.
        tracing_subscriber::fmt()
            .with_writer(std::io::stderr)
            .with_env_filter(tracing_subscriber::EnvFilter::new("error"))
            .init();
        mcp::run_mcp_stdio_server();
        return;
    }
    if raw_args.iter().any(|a| a == "--mcp-config") {
        mcp::print_mcp_config_snippet();
        return;
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();

    let mut args = raw_args.into_iter();
    let mut initial_path = None;
    let mut smoke_render_dir = None;
    let mut bench_frames = None;
    let mut bench_fps_override = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--register-open-with" => {
                match register_open_with() {
                    Ok(exe) => println!("Registered 'Open with 3D Sonic Viewer' -> {exe}"),
                    Err(e) => {
                        eprintln!("Failed to register Open With: {e}");
                        std::process::exit(1);
                    }
                }
                return;
            }
            "--unregister-open-with" => {
                match unregister_open_with() {
                    Ok(()) => println!("Unregistered 'Open with 3D Sonic Viewer'"),
                    Err(e) => {
                        eprintln!("Failed to unregister Open With: {e}");
                        std::process::exit(1);
                    }
                }
                return;
            }
            "--smoke-render" => {
                smoke_render_dir = args.next().map(PathBuf::from);
            }
            "--bench-frames" => {
                bench_frames = args.next().and_then(|v| v.parse::<u32>().ok());
            }
            "--bench-fps" => {
                bench_fps_override = args.next().and_then(|v| match v.to_lowercase().as_str() {
                    "30" => Some(FrameRateLimit::Fps30),
                    "60" => Some(FrameRateLimit::Fps60),
                    "120" => Some(FrameRateLimit::Fps120),
                    "vsync" | "max" | "unlimited" => Some(FrameRateLimit::Unlimited),
                    _ => None,
                });
            }
            "--bench-load" => {
                if let Some(p) = args.next() {
                    let t0 = Instant::now();
                    match load_scene_from_path(std::path::Path::new(&p)) {
                        Ok(s) => {
                            let ms = t0.elapsed().as_secs_f64() * 1000.0;
                            let _ = std::fs::write(
                                "bench_load_out.txt",
                                format!(
                                    "OK | {} | {:.1} ms | tris={} | verts={} | textures={}",
                                    s.name,
                                    ms,
                                    s.total_triangles,
                                    s.total_vertices,
                                    s.textures.len()
                                ),
                            );
                        }
                        Err(e) => {
                            let _ = std::fs::write("bench_load_out.txt", format!("ERR | {e}"));
                        }
                    }
                }
                return;
            }
            _ if initial_path.is_none() => {
                initial_path = Some(PathBuf::from(arg));
            }
            _ => {}
        }
    }

    let _timer_guard = HighResTimerGuard::new();
    let event_loop = EventLoop::<AsyncLoadResult>::with_user_event()
        .build()
        .expect("Failed to create event loop");
    let proxy = event_loop.create_proxy();
    let mut app = DesktopApp::new(
        initial_path,
        smoke_render_dir,
        bench_frames,
        bench_fps_override,
        proxy,
    );
    event_loop
        .run_app(&mut app)
        .expect("Failed to run 3D Sonic Viewer");
}

#[cfg(test)]
mod tests {
    use super::help_text;

    #[test]
    fn help_lists_every_flag() {
        let help = help_text();
        for flag in [
            "--help",
            "--version",
            "--mcp",
            "--mcp-config",
            "--register-open-with",
            "--unregister-open-with",
            "--smoke-render",
            "--bench-frames",
            "--bench-fps",
            "--bench-load",
        ] {
            assert!(help.contains(flag), "help is missing {flag}");
        }
        assert!(help.contains("3d-sonic-viewer [FILE] [OPTIONS]"));
        assert!(help.contains("bench_load_out.txt"));
    }
}
