#![cfg(target_os = "android")]

use jni::objects::{JByteArray, JClass, JObject, JString};
use jni::sys::{jboolean, jfloat, jint, jlong, jstring};
use jni::JNIEnv;
use ndk::native_window::NativeWindow;
use raw_window_handle::{
    AndroidDisplayHandle, AndroidNdkWindowHandle, DisplayHandle, HandleError, HasDisplayHandle,
    HasWindowHandle, RawDisplayHandle, RawWindowHandle, WindowHandle,
};
use serde::Serialize;
use sonic_core::{CameraPreset, ProjectionMode, RenderMode, SonicEngine, ThemeMode};
use sonic_loaders::load_scene_from_bytes;
use std::ptr::NonNull;
use std::sync::Arc;

struct AndroidSurfaceHolder {
    window: NativeWindow,
}

unsafe impl Send for AndroidSurfaceHolder {}
unsafe impl Sync for AndroidSurfaceHolder {}

impl HasWindowHandle for AndroidSurfaceHolder {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let ptr = NonNull::new(self.window.ptr().as_ptr().cast())
            .ok_or(HandleError::Unavailable)?;
        let handle = AndroidNdkWindowHandle::new(ptr);
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::AndroidNdk(handle)) })
    }
}

impl HasDisplayHandle for AndroidSurfaceHolder {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(unsafe {
            DisplayHandle::borrow_raw(RawDisplayHandle::Android(AndroidDisplayHandle::new()))
        })
    }
}

struct NativeHandle {
    engine: SonicEngine,
    _holder: Arc<AndroidSurfaceHolder>,
}

#[derive(Serialize)]
struct NodeDto {
    id: usize,
    name: String,
    parent: Option<usize>,
    visible: bool,
    has_mesh: bool,
}

#[derive(Serialize)]
struct SceneSnapshotDto {
    name: String,
    vertices: usize,
    triangles: usize,
    dim_x: f32,
    dim_y: f32,
    dim_z: f32,
    selected_node: Option<usize>,
    isolated_node: Option<usize>,
    nodes: Vec<NodeDto>,
}

fn with_handle<R>(handle: jlong, f: impl FnOnce(&mut NativeHandle) -> R) -> Option<R> {
    if handle == 0 {
        return None;
    }
    let ptr = handle as *mut NativeHandle;
    let state = unsafe { &mut *ptr };
    Some(f(state))
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativeCreate(
    env: JNIEnv,
    _class: JClass,
    surface: JObject,
    width: jint,
    height: jint,
) -> jlong {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Warn)
            .with_tag("Sonic3D"),
    );

    let Some(native_win) = (unsafe { NativeWindow::from_surface(env.get_raw(), surface.as_raw()) })
    else {
        log::error!("Failed to acquire ANativeWindow from Surface");
        return 0;
    };

    let holder = Arc::new(AndroidSurfaceHolder { window: native_win });
    match SonicEngine::new(holder.clone(), width.max(1) as u32, height.max(1) as u32) {
        Ok(engine) => {
            let boxed = Box::new(NativeHandle {
                engine,
                _holder: holder,
            });
            Box::into_raw(boxed) as jlong
        }
        Err(e) => {
            log::error!("SonicEngine init failed on Android: {e}");
            0
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativeDestroy(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    if handle != 0 {
        unsafe {
            drop(Box::from_raw(handle as *mut NativeHandle));
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativeResize(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    width: jint,
    height: jint,
) {
    with_handle(handle, |h| {
        h.engine.resize(width.max(1) as u32, height.max(1) as u32);
    });
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativeRenderFrame(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    dt: jfloat,
) -> jboolean {
    let keep_going = with_handle(handle, |h| {
        h.engine.update(dt.clamp(0.001, 0.1));
        let _ = h.engine.render_to_surface(|_, _, _, _| {});
        h.engine.needs_redraw()
    })
    .unwrap_or(false);
    if keep_going { 1 } else { 0 }
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativeOrbit(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    dx: jfloat,
    dy: jfloat,
) {
    with_handle(handle, |h| {
        h.engine.camera.orbit(dx, dy);
        h.engine.mark_dirty();
    });
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativePan(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    dx: jfloat,
    dy: jfloat,
) {
    with_handle(handle, |h| {
        let (_, vh) = h.engine.viewport_size();
        h.engine.camera.pan(dx, dy, vh as f32);
        h.engine.mark_dirty();
    });
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativeZoom(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    scale_factor: jfloat,
) {
    with_handle(handle, |h| {
        h.engine.camera.zoom_factor(scale_factor);
        h.engine.mark_dirty();
    });
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativePick(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    x: jfloat,
    y: jfloat,
) -> jint {
    with_handle(handle, |h| {
        h.engine
            .pick_at_screen(x, y)
            .map(|hit| hit.node_id as jint)
            .unwrap_or(-1)
    })
    .unwrap_or(-1)
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativeFocusOrReset(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    with_handle(handle, |h| {
        if h.engine.selected_node.is_some() {
            h.engine.focus_selected_or_all();
        } else {
            h.engine.reset_view();
        }
    });
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativeSetRenderMode(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    mode: jint,
) {
    with_handle(handle, |h| {
        h.engine.settings.render_mode = match mode {
            1 => RenderMode::ClayMatcap,
            2 => RenderMode::Wireframe,
            3 => RenderMode::Unlit,
            4 => RenderMode::WorldNormals,
            5 => RenderMode::Metallic,
            6 => RenderMode::Roughness,
            7 => RenderMode::AmbientOcclusion,
            _ => RenderMode::LitPbr,
        };
        h.engine.mark_dirty();
    });
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativeSetProjection(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    ortho: jboolean,
) {
    with_handle(handle, |h| {
        h.engine.settings.projection = if ortho != 0 {
            ProjectionMode::Orthographic
        } else {
            ProjectionMode::Perspective
        };
        h.engine.mark_dirty();
    });
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativeSetTheme(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    dark: jboolean,
) {
    with_handle(handle, |h| {
        h.engine.settings.theme = if dark != 0 {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        h.engine.mark_dirty();
    });
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativeSetOverlay(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    overlay_id: jint,
    enabled: jboolean,
) {
    let on = enabled != 0;
    with_handle(handle, |h| {
        match overlay_id {
            0 => h.engine.settings.show_bounding_box = on,
            1 => h.engine.settings.show_grid = on,
            2 => h.engine.settings.show_selection_outline = on,
            3 => h.engine.settings.backface_culling = on,
            4 => h.engine.settings.show_shadows = on,
            _ => {}
        }
        h.engine.mark_dirty();
    });
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativeApplyCameraPreset(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    preset_id: jint,
) {
    with_handle(handle, |h| {
        let preset = match preset_id {
            0 => CameraPreset::Front,
            1 => CameraPreset::Back,
            2 => CameraPreset::Top,
            3 => CameraPreset::Bottom,
            4 => CameraPreset::Left,
            5 => CameraPreset::Right,
            _ => CameraPreset::Iso,
        };
        h.engine.camera.apply_preset(preset);
        h.engine.mark_dirty();
    });
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativeToggleNodeVisibility(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    node_id: jint,
) {
    if node_id >= 0 {
        with_handle(handle, |h| h.engine.toggle_node_visibility(node_id as usize));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativeToggleIsolateNode(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    node_id: jint,
) {
    if node_id >= 0 {
        with_handle(handle, |h| h.engine.toggle_isolate_node(node_id as usize));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativeSelectNode(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    node_id: jint,
) {
    with_handle(handle, |h| {
        h.engine
            .select_node(if node_id >= 0 { Some(node_id as usize) } else { None });
    });
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativeLoadModelBytes(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    name: JString,
    ext: JString,
    data: JByteArray,
) -> jstring {
    let name_str: String = env.get_string(&name).map(Into::into).unwrap_or_default();
    let ext_str: String = env.get_string(&ext).map(Into::into).unwrap_or_default();
    let bytes = match env.convert_byte_array(data) {
        Ok(b) => b,
        Err(e) => {
            return env
                .new_string(format!("JNI byte array error: {e}"))
                .map(|s| s.into_raw())
                .unwrap_or(std::ptr::null_mut());
        }
    };

    let msg = match load_scene_from_bytes(&name_str, &ext_str, &bytes) {
        Ok(scene) => {
            with_handle(handle, |h| h.engine.set_scene(scene));
            "OK".to_string()
        }
        Err(e) => e.to_string(),
    };

    env.new_string(msg)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_sonic3d_viewer_SonicBridge_nativeGetSceneSnapshotJson(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let json = with_handle(handle, |h| {
        let dim = h.engine.stats.scene_dimensions;
        let dto = SceneSnapshotDto {
            name: h.engine.scene.name.clone(),
            vertices: h.engine.stats.total_vertices,
            triangles: h.engine.stats.total_triangles,
            dim_x: dim.x,
            dim_y: dim.y,
            dim_z: dim.z,
            selected_node: h.engine.selected_node,
            isolated_node: h.engine.isolated_node,
            nodes: h
                .engine
                .scene
                .nodes
                .iter()
                .map(|n| NodeDto {
                    id: n.id,
                    name: n.name.clone(),
                    parent: n.parent,
                    visible: n.visible,
                    has_mesh: n.mesh_index.is_some(),
                })
                .collect(),
        };
        serde_json::to_string(&dto).unwrap_or_else(|_| "{}".into())
    })
    .unwrap_or_else(|| "{}".into());

    env.new_string(json)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
