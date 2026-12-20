use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use sonic_core::{
    CameraPreset, ProjectionMode, RenderMode, SonicEngine, StudioPreset, ThemeMode,
};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IpcSessionInfo {
    pub pid: u32,
    pub port: u16,
    pub token: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IpcEnvelope {
    pub token: String,
    pub command: IpcCommand,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcCommand {
    Ping,
    OpenModel {
        path: String,
        #[serde(default)]
        render_mode: Option<String>,
        #[serde(default)]
        theme: Option<String>,
        #[serde(default)]
        camera_preset: Option<String>,
        #[serde(default)]
        show_grid: Option<bool>,
        #[serde(default)]
        show_bounding_box: Option<bool>,
        #[serde(default)]
        hide_all: Option<bool>,
    },
    SetCamera {
        #[serde(default)]
        preset: Option<String>,
        #[serde(default)]
        yaw_deg: Option<f32>,
        #[serde(default)]
        pitch_deg: Option<f32>,
        #[serde(default)]
        distance: Option<f32>,
        #[serde(default)]
        projection: Option<String>,
        #[serde(default)]
        reset: bool,
        #[serde(default)]
        focus_selected: bool,
    },
    SetViewSettings {
        #[serde(default)]
        render_mode: Option<String>,
        #[serde(default)]
        theme: Option<String>,
        #[serde(default)]
        show_grid: Option<bool>,
        #[serde(default)]
        show_bounding_box: Option<bool>,
        #[serde(default)]
        show_shadows: Option<bool>,
        #[serde(default)]
        backface_culling: Option<bool>,
        #[serde(default)]
        hide_all: Option<bool>,
        #[serde(default)]
        studio_preset: Option<String>,
        #[serde(default)]
        exposure: Option<f32>,
    },
    SelectNode {
        #[serde(default)]
        query: Option<String>,
        #[serde(default)]
        index: Option<usize>,
        #[serde(default)]
        isolate: bool,
        #[serde(default)]
        clear: bool,
    },
    InspectScene,
    CaptureImage {
        #[serde(default)]
        preset: Option<String>,
        #[serde(default)]
        yaw_deg: Option<f32>,
        #[serde(default)]
        pitch_deg: Option<f32>,
        #[serde(default)]
        width: Option<u32>,
        #[serde(default)]
        height: Option<u32>,
        #[serde(default)]
        four_view: bool,
        #[serde(default)]
        transparent: bool,
        #[serde(default)]
        render_mode: Option<String>,
        #[serde(default)]
        theme: Option<String>,
        #[serde(default)]
        show_grid: Option<bool>,
        #[serde(default)]
        show_bounding_box: Option<bool>,
        #[serde(default)]
        save_path: Option<String>,
    },
    ClearScene,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NodeSummary {
    pub id: usize,
    pub name: String,
    pub has_mesh: bool,
    pub visible: bool,
    pub children_count: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SceneSummary {
    pub empty: bool,
    pub name: String,
    pub source_path: Option<String>,
    pub triangles: usize,
    pub vertices: usize,
    pub meshes: usize,
    pub materials: Vec<String>,
    pub animations: Vec<String>,
    pub dimensions_m: [f32; 3],
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub bounds_center: [f32; 3],
    pub render_mode: String,
    pub theme: String,
    pub projection: String,
    pub selected_node: Option<String>,
    pub isolated_node: Option<String>,
    pub nodes: Vec<NodeSummary>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CapturedImageResult {
    pub saved_path: String,
    pub width: u32,
    pub height: u32,
    pub four_view: bool,
    pub png_base64: String,
    pub scene: SceneSummary,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum IpcResponse {
    Ok {
        message: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        scene: Option<SceneSummary>,
        #[serde(skip_serializing_if = "Option::is_none")]
        image: Option<CapturedImageResult>,
    },
    Err {
        error: String,
    },
}

pub struct LiveIpcRequest {
    pub command: IpcCommand,
    pub reply_tx: mpsc::SyncSender<IpcResponse>,
}

pub struct LiveIpcServerGuard {
    session_file: PathBuf,
    own_pid: u32,
}

impl Drop for LiveIpcServerGuard {
    fn drop(&mut self) {
        if let Ok(text) = std::fs::read_to_string(&self.session_file) {
            if let Ok(info) = serde_json::from_str::<IpcSessionInfo>(&text) {
                if info.pid == self.own_pid {
                    let _ = std::fs::remove_file(&self.session_file);
                }
            }
        }
    }
}

pub fn ipc_session_path() -> Option<PathBuf> {
    let dirs = ProjectDirs::from("com", "Sonic3D", "3D Sonic Viewer")?;
    let dir = dirs.data_local_dir();
    let _ = std::fs::create_dir_all(dir);
    Some(dir.join("live_ipc.json"))
}

pub fn mcp_renders_dir() -> PathBuf {
    if let Some(dirs) = ProjectDirs::from("com", "Sonic3D", "3D Sonic Viewer") {
        let dir = dirs.data_local_dir().join("mcp_renders");
        let _ = std::fs::create_dir_all(&dir);
        return dir;
    }
    std::env::temp_dir().join("sonic_3d_mcp_renders")
}

fn generate_session_token() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id() as u128;
    let mixed = nanos
        .wrapping_mul(6364136223846793005)
        .wrapping_add(pid.wrapping_mul(1442695040888963407));
    format!("{mixed:032x}")
}

/// Starts a zero-overhead loopback listener thread that forwards incoming MCP commands
/// to the live Desktop GUI event loop via `dispatch_fn`.
pub fn start_live_ipc_server<F>(dispatch_fn: F) -> Option<LiveIpcServerGuard>
where
    F: Fn(LiveIpcRequest) -> Result<(), String> + Send + Sync + 'static,
{
    let session_file = ipc_session_path()?;
    let listener = TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    let token = generate_session_token();
    let pid = std::process::id();

    let info = IpcSessionInfo {
        pid,
        port,
        token: token.clone(),
    };
    if let Ok(json) = serde_json::to_string(&info) {
        let _ = std::fs::write(&session_file, json);
    }

    std::thread::Builder::new()
        .name("sonic-ipc".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
                let Ok(mut writer) = stream.try_clone() else {
                    continue;
                };
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                    continue;
                }
                let resp = match serde_json::from_str::<IpcEnvelope>(line.trim()) {
                    Ok(env) if env.token == token => {
                        if matches!(env.command, IpcCommand::Ping) {
                            IpcResponse::Ok {
                                message: "pong".into(),
                                scene: None,
                                image: None,
                            }
                        } else {
                            let (tx, rx) = mpsc::sync_channel(1);
                            match dispatch_fn(LiveIpcRequest {
                                command: env.command,
                                reply_tx: tx,
                            }) {
                                Ok(()) => rx
                                    .recv_timeout(Duration::from_secs(45))
                                    .unwrap_or_else(|_| IpcResponse::Err {
                                        error: "Viewer timed out processing command".into(),
                                    }),
                                Err(e) => IpcResponse::Err { error: e },
                            }
                        }
                    }
                    Ok(_) => IpcResponse::Err {
                        error: "Invalid IPC session token".into(),
                    },
                    Err(e) => IpcResponse::Err {
                        error: format!("Malformed IPC request: {e}"),
                    },
                };
                if let Ok(out) = serde_json::to_string(&resp) {
                    let _ = writer.write_all(out.as_bytes());
                    let _ = writer.write_all(b"\n");
                    let _ = writer.flush();
                }
            }
        })
        .ok()?;

    Some(LiveIpcServerGuard {
        session_file,
        own_pid: pid,
    })
}

/// Sends a command to an already-running Sonic 3D Viewer GUI window via loopback IPC.
pub fn send_to_live_viewer(command: &IpcCommand) -> Result<IpcResponse, String> {
    let session_file = ipc_session_path().ok_or("Cannot resolve local data dir")?;
    let text = std::fs::read_to_string(&session_file)
        .map_err(|_| "No live Sonic 3D Viewer window is currently running".to_string())?;
    let info: IpcSessionInfo =
        serde_json::from_str(&text).map_err(|e| format!("Invalid IPC session file: {e}"))?;

    let addr = format!("127.0.0.1:{}", info.port);
    let mut stream = TcpStream::connect_timeout(
        &addr.parse().map_err(|e| format!("Bad IPC addr: {e}"))?,
        Duration::from_millis(600),
    )
    .map_err(|_| "Live Sonic 3D Viewer window is not responding".to_string())?;

    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    let env = IpcEnvelope {
        token: info.token,
        command: command.clone(),
    };
    let payload = serde_json::to_string(&env).map_err(|e| e.to_string())?;
    stream
        .write_all(payload.as_bytes())
        .map_err(|e| e.to_string())?;
    stream.write_all(b"\n").map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| format!("Failed to read IPC response: {e}"))?;
    serde_json::from_str::<IpcResponse>(line.trim())
        .map_err(|e| format!("Invalid IPC response JSON: {e}"))
}

/// Connects to an already-running Sonic 3D Viewer window, or launches one cleanly if not running yet,
/// then executes `command` on it.
pub fn ensure_live_viewer_and_send(command: &IpcCommand) -> Result<IpcResponse, String> {
    if let Ok(resp) = send_to_live_viewer(command) {
        return Ok(resp);
    }

    // Launch a fresh desktop GUI instance of our own executable (zero extra binaries needed!)
    let exe = std::env::current_exe().map_err(|e| format!("Cannot locate executable: {e}"))?;
    let mut proc_cmd = std::process::Command::new(exe);
    proc_cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    proc_cmd
        .spawn()
        .map_err(|e| format!("Failed to launch Sonic 3D Viewer window: {e}"))?;

    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(120));
        if matches!(send_to_live_viewer(&IpcCommand::Ping), Ok(IpcResponse::Ok { .. })) {
            return send_to_live_viewer(command);
        }
    }
    Err("Timed out waiting for Sonic 3D Viewer window to initialize".into())
}

// =============================================================================
// Shared Scene Summary & Parsing Helpers (used by BOTH Live GUI & Headless MCP)
// =============================================================================

pub fn build_scene_summary(engine: &SonicEngine) -> SceneSummary {
    let dim = engine.scene.bounds.size();
    let bmin = if engine.scene.bounds.is_valid() {
        engine.scene.bounds.min.to_array()
    } else {
        [0.0; 3]
    };
    let bmax = if engine.scene.bounds.is_valid() {
        engine.scene.bounds.max.to_array()
    } else {
        [0.0; 3]
    };
    let bcenter = if engine.scene.bounds.is_valid() {
        engine.scene.bounds.center().to_array()
    } else {
        [0.0; 3]
    };

    let nodes = engine
        .scene
        .nodes
        .iter()
        .take(200)
        .map(|n| NodeSummary {
            id: n.id,
            name: n.name.clone(),
            has_mesh: n.mesh_index.is_some(),
            visible: n.visible,
            children_count: n.children.len(),
        })
        .collect();

    SceneSummary {
        empty: engine.is_empty(),
        name: engine.scene.name.clone(),
        source_path: engine
            .scene
            .source_path
            .as_ref()
            .map(|p| p.display().to_string()),
        triangles: engine.scene.total_triangles,
        vertices: engine.scene.total_vertices,
        meshes: engine.scene.meshes.len(),
        materials: engine
            .scene
            .materials
            .iter()
            .take(64)
            .map(|m| m.name.clone())
            .collect(),
        animations: engine
            .scene
            .animations
            .iter()
            .map(|a| format!("{} ({:.2}s)", a.name, a.duration))
            .collect(),
        dimensions_m: [dim.x, dim.y, dim.z],
        bounds_min: bmin,
        bounds_max: bmax,
        bounds_center: bcenter,
        render_mode: engine.settings.render_mode.label().to_string(),
        theme: match engine.settings.theme {
            ThemeMode::Dark => "dark".into(),
            ThemeMode::Light => "semi-light".into(),
        },
        projection: match engine.settings.projection {
            ProjectionMode::Perspective => "perspective".into(),
            ProjectionMode::Orthographic => "orthographic".into(),
        },
        selected_node: engine
            .selected_node
            .and_then(|id| engine.scene.nodes.get(id))
            .map(|n| n.name.clone()),
        isolated_node: engine
            .isolated_node
            .and_then(|id| engine.scene.nodes.get(id))
            .map(|n| n.name.clone()),
        nodes,
    }
}

pub fn parse_render_mode(s: &str) -> Option<RenderMode> {
    match s.trim().to_lowercase().as_str() {
        "lit" | "pbr" | "lit_pbr" | "lit pbr" => Some(RenderMode::LitPbr),
        "clay" | "matcap" | "clay_matcap" | "clay matcap" => Some(RenderMode::ClayMatcap),
        "wireframe" | "wire" => Some(RenderMode::Wireframe),
        "unlit" | "albedo" => Some(RenderMode::Unlit),
        "normals" | "normal" | "world_normals" => Some(RenderMode::WorldNormals),
        "metallic" | "metal" => Some(RenderMode::Metallic),
        "roughness" | "rough" => Some(RenderMode::Roughness),
        "ao" | "ambient_occlusion" => Some(RenderMode::AmbientOcclusion),
        _ => None,
    }
}

pub fn parse_theme(s: &str) -> Option<ThemeMode> {
    match s.trim().to_lowercase().as_str() {
        "dark" | "night" => Some(ThemeMode::Dark),
        "light" | "semi-light" | "semi_light" | "semilight" => Some(ThemeMode::Light),
        _ => None,
    }
}

pub fn parse_camera_preset(s: &str) -> Option<CameraPreset> {
    match s.trim().to_lowercase().as_str() {
        "front" => Some(CameraPreset::Front),
        "back" | "rear" => Some(CameraPreset::Back),
        "left" => Some(CameraPreset::Left),
        "right" => Some(CameraPreset::Right),
        "top" | "plan" => Some(CameraPreset::Top),
        "bottom" | "bot" => Some(CameraPreset::Bottom),
        "iso" | "isometric" | "perspective" | "3/4" => Some(CameraPreset::Iso),
        _ => None,
    }
}

pub fn parse_projection(s: &str) -> Option<ProjectionMode> {
    match s.trim().to_lowercase().as_str() {
        "persp" | "perspective" => Some(ProjectionMode::Perspective),
        "ortho" | "orthographic" => Some(ProjectionMode::Orthographic),
        _ => None,
    }
}

pub fn parse_studio_preset(s: &str) -> Option<StudioPreset> {
    match s.trim().to_lowercase().as_str() {
        "softbox" | "studio" | "studio_light" | "default" => Some(StudioPreset::StudioLight),
        "cad" | "neutral" | "neutral_cad" => Some(StudioPreset::NeutralCad),
        "warm" | "daylight" | "warm_daylight" => Some(StudioPreset::WarmDaylight),
        "dramatic" | "dark" | "dark_dramatic" => Some(StudioPreset::DarkDramatic),
        _ => None,
    }
}

/// Applies optional render/camera overrides cleanly and renders a single view or 4-view PNG,
/// saving it to `save_path` (or auto-named in `mcp_renders_dir`) and returning base64 PNG + metadata.
#[allow(clippy::too_many_arguments)]
pub fn execute_capture_image(
    engine: &mut SonicEngine,
    preset: Option<&str>,
    yaw_deg: Option<f32>,
    pitch_deg: Option<f32>,
    width: Option<u32>,
    height: Option<u32>,
    four_view: bool,
    transparent: bool,
    render_mode: Option<&str>,
    theme: Option<&str>,
    show_grid: Option<bool>,
    show_bounding_box: Option<bool>,
    save_path: Option<&str>,
) -> Result<CapturedImageResult, String> {
    let saved_settings = engine.settings.clone();
    let saved_cam = engine.camera.clone();

    if let Some(m) = render_mode.and_then(parse_render_mode) {
        engine.settings.render_mode = m;
    }
    if let Some(t) = theme.and_then(parse_theme) {
        engine.settings.theme = t;
    }
    if let Some(g) = show_grid {
        engine.settings.show_grid = g;
    }
    if let Some(b) = show_bounding_box {
        engine.settings.show_bounding_box = b;
    }
    if let Some(p) = preset.and_then(parse_camera_preset) {
        engine.apply_camera_preset(p);
        engine.snap_camera_to_goal();
    }
    if let Some(y) = yaw_deg {
        engine.camera.yaw_goal = y.to_radians();
        engine.camera.yaw = y.to_radians();
    }
    if let Some(p) = pitch_deg {
        let rad = p.clamp(-88.0, 88.0).to_radians();
        engine.camera.pitch_goal = rad;
        engine.camera.pitch = rad;
    }
    engine.update(1.0 / 60.0);

    let png_res = if four_view {
        let tw = width.unwrap_or(640).clamp(160, 1024);
        let th = height.unwrap_or(420).clamp(120, 1024);
        engine.capture_four_view_sheet_png(tw, th)
    } else {
        let w = width.unwrap_or(1024).clamp(128, 2048);
        let h = height.unwrap_or(680).clamp(128, 2048);
        engine.capture_view_png(w, h, transparent)
    };

    let scene = build_scene_summary(engine);

    // Restore prior live viewer state cleanly so inspection captures never disturb user view
    engine.settings = saved_settings;
    engine.camera = saved_cam;
    engine.dirty = true;

    let png_bytes = png_res.map_err(|e| e.to_string())?;
    let (out_w, out_h) = image::load_from_memory(&png_bytes)
        .map(|i| (i.width(), i.height()))
        .unwrap_or((width.unwrap_or(1024), height.unwrap_or(680)));

    let target_path = if let Some(sp) = save_path {
        let pb = PathBuf::from(sp);
        if let Some(parent) = pb.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        pb
    } else {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let safe_name: String = engine
            .scene
            .name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
            .take(36)
            .collect();
        let suffix = if four_view { "4view" } else { "view" };
        mcp_renders_dir().join(format!("{safe_name}_{suffix}_{ts}.png"))
    };

    std::fs::write(&target_path, &png_bytes)
        .map_err(|e| format!("Failed to save rendered PNG: {e}"))?;

    Ok(CapturedImageResult {
        saved_path: target_path.display().to_string(),
        width: out_w,
        height: out_h,
        four_view,
        png_base64: encode_base64(&png_bytes),
        scene,
    })
}

/// Pure-Rust zero-dependency Base64 encoder for MCP `image` content blocks.
pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut chunks = input.chunks_exact(3);
    for c in &mut chunks {
        let n = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | (c[2] as u32);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
    }
    let rem = chunks.remainder();
    match rem.len() {
        1 => {
            let n = (rem[0] as u32) << 16;
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push('=');
            out.push('=');
        }
        2 => {
            let n = ((rem[0] as u32) << 16) | ((rem[1] as u32) << 8);
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_mode_names_parse_and_unknown_names_do_not() {
        for (name, mode) in [
            ("lit", RenderMode::LitPbr),
            ("PBR", RenderMode::LitPbr),
            ("lit_pbr", RenderMode::LitPbr),
            (" Lit PBR ", RenderMode::LitPbr),
            ("clay", RenderMode::ClayMatcap),
            ("MATCAP", RenderMode::ClayMatcap),
            ("clay_matcap", RenderMode::ClayMatcap),
            ("clay matcap", RenderMode::ClayMatcap),
            ("wireframe", RenderMode::Wireframe),
            ("WIRE", RenderMode::Wireframe),
            ("unlit", RenderMode::Unlit),
            ("Albedo", RenderMode::Unlit),
            ("normals", RenderMode::WorldNormals),
            ("Normal", RenderMode::WorldNormals),
            ("world_normals", RenderMode::WorldNormals),
            ("metallic", RenderMode::Metallic),
            ("Metal", RenderMode::Metallic),
            ("roughness", RenderMode::Roughness),
            ("ROUGH", RenderMode::Roughness),
            ("ao", RenderMode::AmbientOcclusion),
            ("Ambient_Occlusion", RenderMode::AmbientOcclusion),
        ] {
            assert_eq!(parse_render_mode(name), Some(mode), "{name:?}");
        }
        for name in ["", "   ", "shaded", "wireframes", "lit-pbr"] {
            assert_eq!(parse_render_mode(name), None, "{name:?}");
        }
    }

    #[test]
    fn theme_names_parse_and_unknown_names_do_not() {
        for (name, mode) in [
            ("dark", ThemeMode::Dark),
            ("NIGHT", ThemeMode::Dark),
            ("light", ThemeMode::Light),
            ("Semi-Light", ThemeMode::Light),
            ("semi_light", ThemeMode::Light),
            ("SEMILIGHT", ThemeMode::Light),
        ] {
            assert_eq!(parse_theme(name), Some(mode), "{name:?}");
        }
        for name in ["", "dim", "auto", "system"] {
            assert_eq!(parse_theme(name), None, "{name:?}");
        }
    }

    #[test]
    fn camera_preset_names_parse_and_unknown_names_do_not() {
        for (name, preset) in [
            ("front", CameraPreset::Front),
            ("Back", CameraPreset::Back),
            ("REAR", CameraPreset::Back),
            ("left", CameraPreset::Left),
            ("Right", CameraPreset::Right),
            ("top", CameraPreset::Top),
            ("PLAN", CameraPreset::Top),
            ("bottom", CameraPreset::Bottom),
            ("BOT", CameraPreset::Bottom),
            ("iso", CameraPreset::Iso),
            ("Isometric", CameraPreset::Iso),
            ("perspective", CameraPreset::Iso),
            (" 3/4 ", CameraPreset::Iso),
        ] {
            assert_eq!(parse_camera_preset(name), Some(preset), "{name:?}");
        }
        for name in ["", "above", "orbit", "front2"] {
            assert_eq!(parse_camera_preset(name), None, "{name:?}");
        }
    }

    #[test]
    fn projection_names_parse_and_unknown_names_do_not() {
        for (name, mode) in [
            ("persp", ProjectionMode::Perspective),
            ("PERSPECTIVE", ProjectionMode::Perspective),
            ("ortho", ProjectionMode::Orthographic),
            (" Orthographic ", ProjectionMode::Orthographic),
        ] {
            assert_eq!(parse_projection(name), Some(mode), "{name:?}");
        }
        for name in ["", "wide", "fisheye", "persp2"] {
            assert_eq!(parse_projection(name), None, "{name:?}");
        }
    }

    #[test]
    fn studio_preset_names_parse_and_unknown_names_do_not() {
        for (name, preset) in [
            ("softbox", StudioPreset::StudioLight),
            ("Studio", StudioPreset::StudioLight),
            ("STUDIO_LIGHT", StudioPreset::StudioLight),
            ("default", StudioPreset::StudioLight),
            ("cad", StudioPreset::NeutralCad),
            ("Neutral", StudioPreset::NeutralCad),
            ("neutral_cad", StudioPreset::NeutralCad),
            ("warm", StudioPreset::WarmDaylight),
            ("DAYLIGHT", StudioPreset::WarmDaylight),
            ("warm_daylight", StudioPreset::WarmDaylight),
            ("dramatic", StudioPreset::DarkDramatic),
            ("DARK", StudioPreset::DarkDramatic),
            ("dark_dramatic", StudioPreset::DarkDramatic),
        ] {
            assert_eq!(parse_studio_preset(name), Some(preset), "{name:?}");
        }
        for name in ["", "outdoor", "soft", "studio2"] {
            assert_eq!(parse_studio_preset(name), None, "{name:?}");
        }
    }
}
