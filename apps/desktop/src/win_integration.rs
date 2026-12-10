use sonic_core::ThemeMode;
use winit::window::Window;

#[cfg(windows)]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
#[cfg(windows)]
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
#[cfg(windows)]
use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
#[cfg(windows)]
use windows_sys::Win32::System::Memory::SetProcessWorkingSetSizeEx;
#[cfg(windows)]
use windows_sys::Win32::System::Threading::GetCurrentProcess;
#[cfg(windows)]
use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
#[cfg(windows)]
use winreg::enums::*;
#[cfg(windows)]
use winreg::RegKey;

#[cfg(windows)]
const APP_ICON_ICO_BYTES: &[u8] = include_bytes!("../../../assets/icon.ico");
const MODEL_EXTENSIONS: &[&str] = &[".glb", ".gltf", ".obj", ".stl", ".ply"];
// Extensions safe to assign as default ProgID when unassigned (keeps .obj untouched if Visual Studio owns it)
const AUTO_DEFAULT_EXTENSIONS: &[&str] = &[".glb", ".gltf", ".stl", ".ply"];
const PROG_ID: &str = "Sonic3DViewer.Model";
const APP_EXE_KEY: &str = "3d-sonic-viewer.exe";

/// Applies native Windows 11 rounded corners, matching subtle border, and themed titlebar colors.
pub fn apply_windows_dwm_style(window: &Window, theme: ThemeMode) {
    #[cfg(windows)]
    {
        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return;
        };
        let hwnd = win32.hwnd.get() as *mut core::ffi::c_void;

        unsafe {
            let corner_pref: u32 = DWMWCP_ROUND as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &corner_pref as *const _ as *const _,
                std::mem::size_of::<u32>() as u32,
            );

            let dark: i32 = if theme == ThemeMode::Dark { 1 } else { 0 };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                &dark as *const _ as *const _,
                std::mem::size_of::<i32>() as u32,
            );

            let (caption_color, text_color, border_color): (u32, u32, u32) = match theme {
                ThemeMode::Dark => (0x001D1510, 0x00FCF8F5, 0x0046352B),
                ThemeMode::Light => (0x00E0D6CE, 0x002A170F, 0x00C8B8AC),
            };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_CAPTION_COLOR as u32,
                &caption_color as *const _ as *const _,
                std::mem::size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_TEXT_COLOR as u32,
                &text_color as *const _ as *const _,
                std::mem::size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR as u32,
                &border_color as *const _ as *const _,
                std::mem::size_of::<u32>() as u32,
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (window, theme);
    }
}

/// Enables Windows 1 ms system timer resolution so FPS caps (30/60/120) hit exact sub-ms pacing
/// instead of Windows's default 15.6 ms timer quantization!
pub struct HighResTimerGuard;

impl HighResTimerGuard {
    pub fn new() -> Self {
        #[cfg(windows)]
        unsafe {
            timeBeginPeriod(1);
        }
        Self
    }
}

impl Drop for HighResTimerGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            timeEndPeriod(1);
        }
    }
}

/// Sleeps precisely until `deadline` using 1 ms OS sleep + sub-millisecond spin finish (zero 15.6 ms stutter!).
pub fn pace_until(deadline: std::time::Instant) {
    let now = std::time::Instant::now();
    if now >= deadline {
        return;
    }
    let remaining = deadline - now;
    if remaining > std::time::Duration::from_millis(2) {
        std::thread::sleep(remaining - std::time::Duration::from_millis(2));
    }
    while std::time::Instant::now() < deadline {
        std::hint::spin_loop();
    }
}

/// Hints Windows Memory Manager to reclaim one-time startup/shader-compiler pages after init.
pub fn trim_unused_working_set() {
    #[cfg(windows)]
    unsafe {
        let _ = SetProcessWorkingSetSizeEx(GetCurrentProcess(), usize::MAX, usize::MAX, 0);
    }
}

/// Checks if "Open With 3D Sonic Viewer" is currently registered in HKCU.
pub fn is_open_with_registered() -> bool {
    #[cfg(windows)]
    {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        hkcu.open_subkey(format!(
            r"Software\Classes\Applications\{APP_EXE_KEY}\shell\open\command"
        ))
        .is_ok()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(windows)]
fn write_standalone_ico_file() -> Option<String> {
    let dirs = directories::ProjectDirs::from("com", "Sonic3D", "3D Sonic Viewer")?;
    let dir = dirs.data_local_dir();
    let _ = std::fs::create_dir_all(dir);
    let ico_path = dir.join("sonic_3d_viewer_icon.ico");
    std::fs::write(&ico_path, APP_ICON_ICO_BYTES).ok()?;
    Some(ico_path.to_string_lossy().to_string())
}

#[cfg(windows)]
fn refresh_windows_shell_icons() {
    unsafe {
        SHChangeNotify(
            SHCNE_ASSOCCHANGED as i32,
            SHCNF_IDLIST,
            core::ptr::null(),
            core::ptr::null(),
        );
    }
    let _ = std::process::Command::new("ie4uinit.exe")
        .arg("-show")
        .spawn();
}

/// Registers "Open with 3D Sonic Viewer" + crisp crystal-titanium icons for `.glb`, `.gltf`,
/// `.obj`, `.stl`, and `.ply` in HKCU (no Admin privileges required!).
pub fn register_open_with() -> Result<String, String> {
    #[cfg(windows)]
    {
        let exe_path = std::env::current_exe()
            .map_err(|e| format!("Failed to locate executable: {e}"))?;
        let exe_str = exe_path.to_string_lossy().to_string();
        let command = format!("\"{exe_str}\" \"%1\"");

        // Write standalone .ico into %LOCALAPPDATA% so Windows Explorer never serves stale cached EXE icons!
        let icon_str = write_standalone_ico_file().unwrap_or_else(|| format!("\"{exe_str}\",0"));

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let classes = hkcu
            .create_subkey(r"Software\Classes")
            .map_err(|e| format!("Registry access error: {e}"))?
            .0;

        // 1. Register ProgID (with Application metadata for Windows 11 modern "Open with..." dialog)
        let (prog_key, _) = classes
            .create_subkey(PROG_ID)
            .map_err(|e| e.to_string())?;
        let _ = prog_key.set_value("", &"3D Sonic Viewer Model");
        let _ = prog_key.set_value("FriendlyTypeName", &"3D Sonic Viewer Model");
        if let Ok((app_meta, _)) = prog_key.create_subkey("Application") {
            let _ = app_meta.set_value("ApplicationName", &"3D Sonic Viewer");
            let _ = app_meta.set_value("ApplicationDescription", &"Ultra-Lightweight Rust 3D Viewer");
            let _ = app_meta.set_value("ApplicationIcon", &icon_str);
        }
        if let Ok((icon_k, _)) = prog_key.create_subkey("DefaultIcon") {
            let _ = icon_k.set_value("", &icon_str);
        }
        if let Ok((cmd_k, _)) = prog_key.create_subkey(r"shell\open\command") {
            let _ = cmd_k.set_value("", &command);
        }

        // 2. Register Applications\3d-sonic-viewer.exe (Windows "Open With" dialog entry + DefaultIcon)
        let (app_key, _) = classes
            .create_subkey(format!(r"Applications\{APP_EXE_KEY}"))
            .map_err(|e| e.to_string())?;
        let _ = app_key.set_value("FriendlyAppName", &"3D Sonic Viewer");
        if let Ok((icon_k, _)) = app_key.create_subkey("DefaultIcon") {
            let _ = icon_k.set_value("", &icon_str);
        }
        if let Ok((open_k, _)) = app_key.create_subkey(r"shell\open") {
            let _ = open_k.set_value("FriendlyAppName", &"3D Sonic Viewer");
            let _ = open_k.set_value("Icon", &icon_str);
            if let Ok((cmd_k, _)) = open_k.create_subkey("command") {
                let _ = cmd_k.set_value("", &command);
            }
        }
        if let Ok((supp_k, _)) = app_key.create_subkey("SupportedTypes") {
            for ext in MODEL_EXTENSIONS {
                let _ = supp_k.set_value(ext, &"");
            }
        }

        // 3. Register Capabilities + RegisteredApplications (Windows 11 Settings -> Default Apps & Open With)
        if let Ok((cap_k, _)) =
            hkcu.create_subkey(r"Software\Sonic3D\3D Sonic Viewer\Capabilities")
        {
            let _ = cap_k.set_value("ApplicationName", &"3D Sonic Viewer");
            let _ = cap_k.set_value(
                "ApplicationDescription",
                &"Ultra-Lightweight Rust 3D Model Viewer",
            );
            let _ = cap_k.set_value("ApplicationIcon", &icon_str);
            if let Ok((fa_k, _)) = cap_k.create_subkey("FileAssociations") {
                for ext in MODEL_EXTENSIONS {
                    let _ = fa_k.set_value(ext, &PROG_ID);
                }
            }
        }
        if let Ok((reg_apps, _)) = hkcu.create_subkey(r"Software\RegisteredApplications") {
            let _ = reg_apps.set_value(
                "3D Sonic Viewer",
                &r"Software\Sonic3D\3D Sonic Viewer\Capabilities",
            );
        }

        // 4. Register each 3D extension (OpenWithProgids + OpenWithList + right-click menu + default ProgID for .glb/.gltf/.stl/.ply)
        for ext in MODEL_EXTENSIONS {
            let (ext_key, _) = classes.create_subkey(ext).map_err(|e| e.to_string())?;

            // Set default ProgID on 3D-only extensions if empty or already ours so Explorer shows our custom icon!
            if AUTO_DEFAULT_EXTENSIONS.contains(ext) {
                let existing: String = ext_key.get_value("").unwrap_or_default();
                if existing.is_empty() || existing == PROG_ID {
                    let _ = ext_key.set_value("", &PROG_ID);
                }
            }

            if let Ok((owp, _)) = ext_key.create_subkey("OpenWithProgids") {
                let _ = owp.set_value(PROG_ID, &"");
            }
            if let Ok((owl, _)) = ext_key.create_subkey("OpenWithList") {
                let _ = owl.create_subkey(APP_EXE_KEY);
            }
            if let Ok((ctx, _)) = ext_key.create_subkey(r"shell\OpenWith3DSonicViewer") {
                let _ = ctx.set_value("", &"Open with 3D Sonic Viewer");
                let _ = ctx.set_value("Icon", &icon_str);
                if let Ok((cmd, _)) = ctx.create_subkey("command") {
                    let _ = cmd.set_value("", &command);
                }
            }
        }

        refresh_windows_shell_icons();
        Ok(exe_str)
    }
    #[cfg(not(windows))]
    {
        Err("Open With registration is only supported on Windows".into())
    }
}

/// Cleanly removes all 3D Sonic Viewer registry entries from HKCU.
pub fn unregister_open_with() -> Result<(), String> {
    #[cfg(windows)]
    {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(classes) = hkcu.open_subkey_with_flags(r"Software\Classes", KEY_ALL_ACCESS) {
            let _ = classes.delete_subkey_all(PROG_ID);
            let _ = classes.delete_subkey_all(format!(r"Applications\{APP_EXE_KEY}"));
            for ext in MODEL_EXTENSIONS {
                if let Ok(ext_k) = classes.open_subkey_with_flags(ext, KEY_ALL_ACCESS) {
                    let existing: String = ext_k.get_value("").unwrap_or_default();
                    if existing == PROG_ID {
                        let _ = ext_k.delete_value("");
                    }
                    if let Ok(owp) = ext_k.open_subkey_with_flags("OpenWithProgids", KEY_ALL_ACCESS)
                    {
                        let _ = owp.delete_value(PROG_ID);
                    }
                    if let Ok(owl) = ext_k.open_subkey_with_flags("OpenWithList", KEY_ALL_ACCESS) {
                        let _ = owl.delete_subkey_all(APP_EXE_KEY);
                    }
                    let _ = ext_k.delete_subkey_all(r"shell\OpenWith3DSonicViewer");
                }
            }
        }
        if let Ok(reg_apps) =
            hkcu.open_subkey_with_flags(r"Software\RegisteredApplications", KEY_ALL_ACCESS)
        {
            let _ = reg_apps.delete_value("3D Sonic Viewer");
        }
        let _ = hkcu.delete_subkey_all(r"Software\Sonic3D");
        refresh_windows_shell_icons();
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}
