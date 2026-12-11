use crate::ipc::{
    build_scene_summary, ensure_live_viewer_and_send, execute_capture_image, send_to_live_viewer,
    IpcCommand, IpcResponse,
};
use serde_json::{json, Value};
use sonic_core::SonicEngine;
use sonic_loaders::{hdr_loader, is_hdr_path, load_scene_from_path};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

const SERVER_NAME: &str = "sonic-3d-viewer";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Prints a ready-to-paste MCP client configuration JSON snippet for Antigravity, Claude Desktop, Cursor, etc.
pub fn print_mcp_config_snippet() {
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "3d-sonic-viewer.exe".into());
    let cfg = json!({
        "mcpServers": {
            "sonic-3d-viewer": {
                "command": exe,
                "args": ["--mcp"]
            }
        }
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&cfg).unwrap_or_else(|_| cfg.to_string())
    );
}

struct McpState {
    headless_engine: Option<SonicEngine>,
    headless_loaded_path: Option<PathBuf>,
}

impl McpState {
    fn new() -> Self {
        Self {
            headless_engine: None,
            headless_loaded_path: None,
        }
    }

    fn ensure_headless_engine(&mut self) -> Result<&mut SonicEngine, String> {
        if self.headless_engine.is_none() {
            let engine = SonicEngine::new_headless(1024, 680)
                .map_err(|e| format!("Failed to initialize headless GPU engine: {e}"))?;
            self.headless_engine = Some(engine);
        }
        Ok(self.headless_engine.as_mut().unwrap())
    }

    fn load_into_headless(&mut self, path: &Path) -> Result<(), String> {
        let canonical = path.to_path_buf();
        let needs_load = self.headless_loaded_path.as_ref() != Some(&canonical);
        if needs_load {
            if is_hdr_path(path) {
                let hdr = hdr_loader::load_hdr_from_path(path).map_err(|e| e.to_string())?;
                let engine = self.ensure_headless_engine()?;
                engine.set_hdr_environment(hdr);
            } else {
                let scene = load_scene_from_path(path).map_err(|e| e.to_string())?;
                let engine = self.ensure_headless_engine()?;
                engine.set_scene(scene);
                engine.update(1.0 / 60.0);
                self.headless_loaded_path = Some(canonical);
            }
        }
        Ok(())
    }
}

/// Runs the Model Context Protocol (MCP) JSON-RPC 2.0 stdio server loop until stdin closes.
pub fn run_mcp_stdio_server() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    let mut state = McpState::new();

    for line_res in stdin.lock().lines() {
        let Ok(line) = line_res else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err_resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": {
                        "code": -32700,
                        "message": format!("Parse error: {e}")
                    }
                });
                write_json_line(&mut out, &err_resp);
                continue;
            }
        };

        let id = req.get("id").cloned();
        let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

        // JSON-RPC notifications have no `id` and must NOT produce a response
        if id.is_none() {
            continue;
        }
        let id = id.unwrap();

        let response = match method {
            "initialize" => {
                let client_proto = params
                    .get("protocolVersion")
                    .and_then(|v| v.as_str())
                    .unwrap_or("2024-11-05");
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "protocolVersion": client_proto,
                        "capabilities": {
                            "tools": {
                                "listChanged": false
                            }
                        },
                        "serverInfo": {
                            "name": SERVER_NAME,
                            "version": SERVER_VERSION
                        },
                        "instructions": "Sonic 3D Viewer MCP server: display 3D models (.glb, .gltf, .obj, .stl, .ply, .hdr) live on the user's desktop, inspect exact geometry/dimensions/hierarchy, control camera/render modes, and render studio single-view or 4-view PNG previews directly back to the AI."
                    }
                })
            }
            "ping" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {}
            }),
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "tools": tool_definitions()
                }
            }),
            "tools/call" => {
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let tool_result = handle_tool_call(&mut state, name, &args);
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": tool_result
                })
            }
            other => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {
                    "code": -32601,
                    "message": format!("Method not found: {other}")
                }
            }),
        };

        write_json_line(&mut out, &response);
    }
}

fn write_json_line(out: &mut impl Write, val: &Value) {
    if let Ok(s) = serde_json::to_string(val) {
        let _ = out.write_all(s.as_bytes());
        let _ = out.write_all(b"\n");
        let _ = out.flush();
    }
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "open_model",
            "description": "Open and display a 3D model (.glb, .gltf, .obj, .stl, .ply) or .hdr studio environment live in the Sonic 3D Viewer desktop window (auto-launches the window if closed, or updates the already-open window immediately). Optionally returns a rendered PNG preview image right back to the AI.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Absolute path to the 3D model (.glb, .gltf, .obj, .stl, .ply) or .hdr file."
                    },
                    "render_mode": {
                        "type": "string",
                        "enum": ["lit", "clay", "wireframe", "unlit", "normals", "metallic", "roughness", "ao"],
                        "description": "Optional render mode to apply."
                    },
                    "theme": {
                        "type": "string",
                        "enum": ["dark", "semi-light"],
                        "description": "Optional UI/studio theme."
                    },
                    "camera_preset": {
                        "type": "string",
                        "enum": ["iso", "front", "back", "left", "right", "top", "bottom"],
                        "description": "Optional camera angle preset."
                    },
                    "show_grid": { "type": "boolean" },
                    "show_bounding_box": { "type": "boolean" },
                    "hide_all": { "type": "boolean", "description": "Pure viewport mode hiding all HUD panels and overlays." },
                    "return_preview": {
                        "type": "boolean",
                        "default": true,
                        "description": "If true (default), also captures and returns a PNG preview image so the AI can visually inspect the displayed model."
                    },
                    "four_view": {
                        "type": "boolean",
                        "default": false,
                        "description": "When return_preview is true, render a 2x2 4-view studio contact sheet (Iso, Front, Right, Top)."
                    }
                },
                "required": ["path"]
            }
        },
        {
            "name": "render_model_views",
            "description": "Render crisp GPU studio PNG images of a 3D model (single custom view or a 2x2 4-view contact sheet: Iso, Front, Right, Top) and return the PNG image directly to the AI along with the saved file path and geometry telemetry. Works both on the currently open live viewer model and headlessly on any file path.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Optional absolute path to a 3D model file. If omitted, captures the model currently open in Sonic 3D Viewer."
                    },
                    "headless": {
                        "type": "boolean",
                        "default": true,
                        "description": "When path is provided: true renders offscreen without opening/stealing window focus; false opens and renders via the live desktop window."
                    },
                    "four_view": {
                        "type": "boolean",
                        "default": false,
                        "description": "If true, renders a 2x2 studio sheet (Isometric, Front, Right, Top) in a single image."
                    },
                    "preset": {
                        "type": "string",
                        "enum": ["iso", "front", "back", "left", "right", "top", "bottom"],
                        "description": "Camera preset for single-view renders."
                    },
                    "yaw_deg": { "type": "number", "description": "Optional custom camera yaw angle in degrees." },
                    "pitch_deg": { "type": "number", "description": "Optional custom camera pitch angle in degrees (-88 to 88)." },
                    "width": { "type": "integer", "description": "Image width in pixels (single view default 1024; 4-view per-tile default 640)." },
                    "height": { "type": "integer", "description": "Image height in pixels (single view default 680; 4-view per-tile default 420)." },
                    "render_mode": {
                        "type": "string",
                        "enum": ["lit", "clay", "wireframe", "unlit", "normals", "metallic", "roughness", "ao"]
                    },
                    "theme": {
                        "type": "string",
                        "enum": ["dark", "semi-light"]
                    },
                    "transparent": { "type": "boolean", "default": false, "description": "Transparent background for single-view renders." },
                    "show_grid": { "type": "boolean" },
                    "show_bounding_box": { "type": "boolean" },
                    "save_path": {
                        "type": "string",
                        "description": "Optional absolute PNG output path. If omitted, saves into Sonic 3D Viewer's local mcp_renders folder."
                    }
                }
            }
        },
        {
            "name": "inspect_scene",
            "description": "Inspect exact 3D model geometry and metadata (dimensions W/H/D in meters, bounding box min/max/center, triangle/vertex/mesh counts, node hierarchy, materials, and animations) for either a specified file path or the model currently displayed in the live viewer.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Optional absolute path to inspect directly without opening a window. If omitted, inspects the live viewer."
                    }
                }
            }
        },
        {
            "name": "set_camera",
            "description": "Control the live Sonic 3D Viewer camera (snap to standard orthographic/isometric views, set custom yaw/pitch/distance, switch projection, reset view, or focus selected part).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "preset": {
                        "type": "string",
                        "enum": ["iso", "front", "back", "left", "right", "top", "bottom"]
                    },
                    "yaw_deg": { "type": "number" },
                    "pitch_deg": { "type": "number" },
                    "distance": { "type": "number" },
                    "projection": { "type": "string", "enum": ["perspective", "orthographic"] },
                    "reset": { "type": "boolean", "default": false },
                    "focus_selected": { "type": "boolean", "default": false }
                }
            }
        },
        {
            "name": "set_view_settings",
            "description": "Update live rendering, shading, theme, lighting, and overlay settings in the open Sonic 3D Viewer window.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "render_mode": {
                        "type": "string",
                        "enum": ["lit", "clay", "wireframe", "unlit", "normals", "metallic", "roughness", "ao"]
                    },
                    "theme": { "type": "string", "enum": ["dark", "semi-light"] },
                    "show_grid": { "type": "boolean" },
                    "show_bounding_box": { "type": "boolean" },
                    "show_shadows": { "type": "boolean" },
                    "backface_culling": { "type": "boolean" },
                    "hide_all": { "type": "boolean" },
                    "studio_preset": { "type": "string", "enum": ["softbox", "cad", "warm", "dramatic"] },
                    "exposure": { "type": "number", "description": "Exposure multiplier (0.2 to 3.0)." }
                }
            }
        },
        {
            "name": "select_node",
            "description": "Select or isolate a specific part/node in the live Sonic 3D Viewer scene hierarchy by name substring or index.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Case-insensitive node name substring to match." },
                    "index": { "type": "integer", "description": "Direct node ID index." },
                    "isolate": { "type": "boolean", "default": false, "description": "If true, isolate only this node and its children." },
                    "clear": { "type": "boolean", "default": false, "description": "If true, clear selection and exit isolation." }
                }
            }
        },
        {
            "name": "clear_scene",
            "description": "Clear the active 3D model from the live Sonic 3D Viewer workspace and return to the Welcome gallery.",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        }
    ])
}

fn tool_ok_text(text: String) -> Value {
    json!({
        "content": [
            { "type": "text", "text": text }
        ],
        "isError": false
    })
}

fn tool_err(msg: impl Into<String>) -> Value {
    json!({
        "content": [
            { "type": "text", "text": msg.into() }
        ],
        "isError": true
    })
}

fn tool_ok_with_image(summary_json: Value, png_base64: String) -> Value {
    let text = serde_json::to_string_pretty(&summary_json).unwrap_or_else(|_| summary_json.to_string());
    json!({
        "content": [
            {
                "type": "image",
                "data": png_base64,
                "mimeType": "image/png"
            },
            {
                "type": "text",
                "text": text
            }
        ],
        "isError": false
    })
}

fn opt_str(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(|v| v.as_str()).map(|s| s.to_string())
}

fn opt_bool(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(|v| v.as_bool())
}

fn opt_f32(args: &Value, key: &str) -> Option<f32> {
    args.get(key).and_then(|v| v.as_f64()).map(|n| n as f32)
}

fn opt_u32(args: &Value, key: &str) -> Option<u32> {
    args.get(key).and_then(|v| v.as_u64()).map(|n| n as u32)
}

fn handle_tool_call(state: &mut McpState, name: &str, args: &Value) -> Value {
    match name {
        "open_model" => {
            let Some(path) = opt_str(args, "path") else {
                return tool_err("Missing required parameter: path");
            };
            if !Path::new(&path).exists() {
                return tool_err(format!("File does not exist: {path}"));
            }
            let open_cmd = IpcCommand::OpenModel {
                path: path.clone(),
                render_mode: opt_str(args, "render_mode"),
                theme: opt_str(args, "theme"),
                camera_preset: opt_str(args, "camera_preset"),
                show_grid: opt_bool(args, "show_grid"),
                show_bounding_box: opt_bool(args, "show_bounding_box"),
                hide_all: opt_bool(args, "hide_all"),
            };

            let open_resp = match ensure_live_viewer_and_send(&open_cmd) {
                Ok(r) => r,
                Err(e) => return tool_err(e),
            };
            let scene_summary = match open_resp {
                IpcResponse::Ok { scene, message, .. } => (scene, message),
                IpcResponse::Err { error } => return tool_err(error),
            };

            let return_preview = opt_bool(args, "return_preview").unwrap_or(true);
            if return_preview && !is_hdr_path(Path::new(&path)) {
                let cap_cmd = IpcCommand::CaptureImage {
                    preset: opt_str(args, "camera_preset"),
                    yaw_deg: None,
                    pitch_deg: None,
                    width: None,
                    height: None,
                    four_view: opt_bool(args, "four_view").unwrap_or(false),
                    transparent: false,
                    render_mode: opt_str(args, "render_mode"),
                    theme: opt_str(args, "theme"),
                    show_grid: opt_bool(args, "show_grid"),
                    show_bounding_box: opt_bool(args, "show_bounding_box"),
                    save_path: None,
                };
                if let Ok(IpcResponse::Ok {
                    image: Some(img), ..
                }) = send_to_live_viewer(&cap_cmd)
                {
                    let meta = json!({
                        "message": scene_summary.1,
                        "preview_path": img.saved_path,
                        "preview_size": [img.width, img.height],
                        "four_view": img.four_view,
                        "scene": img.scene
                    });
                    return tool_ok_with_image(meta, img.png_base64);
                }
            }

            let meta = json!({
                "message": scene_summary.1,
                "scene": scene_summary.0
            });
            tool_ok_text(serde_json::to_string_pretty(&meta).unwrap_or_default())
        }

        "render_model_views" => {
            let path_opt = opt_str(args, "path");
            let headless = opt_bool(args, "headless").unwrap_or(true);
            let four_view = opt_bool(args, "four_view").unwrap_or(false);
            let transparent = opt_bool(args, "transparent").unwrap_or(false);
            let preset = opt_str(args, "preset");
            let yaw_deg = opt_f32(args, "yaw_deg");
            let pitch_deg = opt_f32(args, "pitch_deg");
            let width = opt_u32(args, "width");
            let height = opt_u32(args, "height");
            let render_mode = opt_str(args, "render_mode");
            let theme = opt_str(args, "theme");
            let show_grid = opt_bool(args, "show_grid");
            let show_bounding_box = opt_bool(args, "show_bounding_box");
            let save_path = opt_str(args, "save_path");

            if let Some(path_str) = path_opt {
                let p = Path::new(&path_str);
                if !p.exists() {
                    return tool_err(format!("File does not exist: {path_str}"));
                }
                if headless {
                    if let Err(e) = state.load_into_headless(p) {
                        return tool_err(e);
                    }
                    let engine = match state.ensure_headless_engine() {
                        Ok(e) => e,
                        Err(e) => return tool_err(e),
                    };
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
                            let meta = json!({
                                "mode": "headless",
                                "saved_path": img.saved_path,
                                "size": [img.width, img.height],
                                "four_view": img.four_view,
                                "scene": img.scene
                            });
                            return tool_ok_with_image(meta, img.png_base64);
                        }
                        Err(e) => return tool_err(e),
                    }
                } else {
                    // Open in live viewer first, then capture via live GPU
                    let open_cmd = IpcCommand::OpenModel {
                        path: path_str,
                        render_mode: render_mode.clone(),
                        theme: theme.clone(),
                        camera_preset: preset.clone(),
                        show_grid,
                        show_bounding_box,
                        hide_all: None,
                    };
                    if let Err(e) = ensure_live_viewer_and_send(&open_cmd) {
                        return tool_err(e);
                    }
                }
            }

            let cap_cmd = IpcCommand::CaptureImage {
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
            };
            match send_to_live_viewer(&cap_cmd) {
                Ok(IpcResponse::Ok {
                    image: Some(img), ..
                }) => {
                    let meta = json!({
                        "mode": "live_viewer",
                        "saved_path": img.saved_path,
                        "size": [img.width, img.height],
                        "four_view": img.four_view,
                        "scene": img.scene
                    });
                    tool_ok_with_image(meta, img.png_base64)
                }
                Ok(IpcResponse::Ok { message, .. }) => tool_ok_text(message),
                Ok(IpcResponse::Err { error }) => tool_err(error),
                Err(e) => tool_err(format!(
                    "{e}. Provide `path` to render headlessly, or call `open_model` first."
                )),
            }
        }

        "inspect_scene" => {
            if let Some(path_str) = opt_str(args, "path") {
                let p = Path::new(&path_str);
                if !p.exists() {
                    return tool_err(format!("File does not exist: {path_str}"));
                }
                match load_scene_from_path(p) {
                    Ok(scene) => {
                        let dim = scene.bounds.size();
                        let summary = json!({
                            "empty": scene.is_empty(),
                            "name": scene.name,
                            "source_path": path_str,
                            "triangles": scene.total_triangles,
                            "vertices": scene.total_vertices,
                            "meshes": scene.meshes.len(),
                            "materials": scene.materials.iter().take(64).map(|m| &m.name).collect::<Vec<_>>(),
                            "animations": scene.animations.iter().map(|a| format!("{} ({:.2}s)", a.name, a.duration)).collect::<Vec<_>>(),
                            "dimensions_m": [dim.x, dim.y, dim.z],
                            "bounds_min": scene.bounds.min.to_array(),
                            "bounds_max": scene.bounds.max.to_array(),
                            "bounds_center": scene.bounds.center().to_array(),
                            "node_count": scene.nodes.len(),
                            "nodes": scene.nodes.iter().take(200).map(|n| json!({
                                "id": n.id,
                                "name": n.name,
                                "has_mesh": n.mesh_index.is_some(),
                                "visible": n.visible,
                                "children_count": n.children.len()
                            })).collect::<Vec<_>>()
                        });
                        return tool_ok_text(
                            serde_json::to_string_pretty(&summary).unwrap_or_default(),
                        );
                    }
                    Err(e) => return tool_err(format!("Failed to parse 3D model: {e}")),
                }
            }

            if let Ok(IpcResponse::Ok {
                scene: Some(s), ..
            }) = send_to_live_viewer(&IpcCommand::InspectScene)
            {
                return tool_ok_text(serde_json::to_string_pretty(&s).unwrap_or_default());
            }

            if let Some(engine) = &state.headless_engine {
                let s = build_scene_summary(engine);
                return tool_ok_text(serde_json::to_string_pretty(&s).unwrap_or_default());
            }

            tool_err("No live viewer window is open and no path was provided. Pass `path` or call `open_model` first.")
        }

        "set_camera" => {
            let cmd = IpcCommand::SetCamera {
                preset: opt_str(args, "preset"),
                yaw_deg: opt_f32(args, "yaw_deg"),
                pitch_deg: opt_f32(args, "pitch_deg"),
                distance: opt_f32(args, "distance"),
                projection: opt_str(args, "projection"),
                reset: opt_bool(args, "reset").unwrap_or(false),
                focus_selected: opt_bool(args, "focus_selected").unwrap_or(false),
            };
            forward_simple_live(&cmd)
        }

        "set_view_settings" => {
            let cmd = IpcCommand::SetViewSettings {
                render_mode: opt_str(args, "render_mode"),
                theme: opt_str(args, "theme"),
                show_grid: opt_bool(args, "show_grid"),
                show_bounding_box: opt_bool(args, "show_bounding_box"),
                show_shadows: opt_bool(args, "show_shadows"),
                backface_culling: opt_bool(args, "backface_culling"),
                hide_all: opt_bool(args, "hide_all"),
                studio_preset: opt_str(args, "studio_preset"),
                exposure: opt_f32(args, "exposure"),
            };
            forward_simple_live(&cmd)
        }

        "select_node" => {
            let cmd = IpcCommand::SelectNode {
                query: opt_str(args, "query"),
                index: args.get("index").and_then(|v| v.as_u64()).map(|n| n as usize),
                isolate: opt_bool(args, "isolate").unwrap_or(false),
                clear: opt_bool(args, "clear").unwrap_or(false),
            };
            forward_simple_live(&cmd)
        }

        "clear_scene" => forward_simple_live(&IpcCommand::ClearScene),

        other => tool_err(format!("Unknown MCP tool: {other}")),
    }
}

fn forward_simple_live(cmd: &IpcCommand) -> Value {
    match send_to_live_viewer(cmd) {
        Ok(IpcResponse::Ok { message, scene, .. }) => {
            let payload = json!({
                "message": message,
                "scene": scene
            });
            tool_ok_text(serde_json::to_string_pretty(&payload).unwrap_or_default())
        }
        Ok(IpcResponse::Err { error }) => tool_err(error),
        Err(e) => tool_err(e),
    }
}
