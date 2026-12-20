use serde::Deserialize;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

pub const GITHUB_REPO: &str = "MhDTam/sonic-3d-viewer";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub asset_name: String,
    pub download_url: String,
    pub sha256_url: Option<String>,
    pub asset_size: u64,
}

#[derive(Debug, Clone)]
pub enum UpdateEvent {
    Checking,
    UpToDate { silent: bool },
    Available(UpdateInfo),
    Progress(f32),
    Installing,
    Error(String),
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Automatically disables GitHub self-updating when installed from the Microsoft Store (MSIX).
#[cfg(windows)]
pub fn is_msix_packaged() -> bool {
    use windows_sys::Win32::Foundation::APPMODEL_ERROR_NO_PACKAGE;
    use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
    let mut len = 0u32;
    let rc = unsafe { GetCurrentPackageFullName(&mut len, std::ptr::null_mut()) };
    rc != APPMODEL_ERROR_NO_PACKAGE
}

#[cfg(not(windows))]
pub fn is_msix_packaged() -> bool {
    false
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let core = raw.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next()?;
    let mut it = core.split('.');
    let major = it.next()?.parse::<u64>().ok()?;
    let minor = it.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let patch = it.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    Some((major, minor, patch))
}

pub fn is_newer_version(remote_tag: &str, current: &str) -> bool {
    match (parse_semver(remote_tag), parse_semver(current)) {
        (Some(r), Some(c)) => r > c,
        _ => false,
    }
}

pub struct UpdaterHandle {
    busy: Arc<AtomicBool>,
}

impl UpdaterHandle {
    pub fn new() -> Self {
        Self {
            busy: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn check_async(&self, delay_secs: u64, on_event: impl Fn(UpdateEvent) + Send + 'static) {
        if is_msix_packaged() || self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let busy = self.busy.clone();
        thread::Builder::new()
            .name("sonic-updater".into())
            .spawn(move || {
                if delay_secs > 0 {
                    thread::sleep(std::time::Duration::from_secs(delay_secs));
                } else {
                    on_event(UpdateEvent::Checking);
                }
                match fetch_latest() {
                    Ok(Some(info)) => on_event(UpdateEvent::Available(info)),
                    Ok(None) => on_event(UpdateEvent::UpToDate {
                        silent: delay_secs > 0,
                    }),
                    Err(e) => {
                        if delay_secs == 0 {
                            on_event(UpdateEvent::Error(e));
                        }
                    }
                }
                busy.store(false, Ordering::SeqCst);
            })
            .ok();
    }

    pub fn install_async(
        &self,
        info: UpdateInfo,
        on_event: impl Fn(UpdateEvent) + Send + 'static,
    ) {
        if is_msix_packaged() || self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let busy = self.busy.clone();
        thread::Builder::new()
            .name("sonic-update-dl".into())
            .spawn(move || {
                if let Err(e) = download_and_swap(&info, &on_event) {
                    on_event(UpdateEvent::Error(e));
                }
                busy.store(false, Ordering::SeqCst);
            })
            .ok();
    }
}

fn fetch_latest() -> Result<Option<UpdateInfo>, String> {
    let url = format!("https://api.github.com/repos/{}/releases/latest", GITHUB_REPO);
    let body = http_get(&url, true, &|_, _| {})?;
    let rel: GhRelease = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    if !is_newer_version(&rel.tag_name, CURRENT_VERSION) {
        return Ok(None);
    }
    let asset = rel
        .assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
        .or_else(|| {
            rel.assets.iter().find(|a| {
                let l = a.name.to_ascii_lowercase();
                l.ends_with(".zip") && (l.contains("win") || l.contains("x64"))
            })
        })
        .ok_or_else(|| "No Windows download asset found".to_string())?;
    let sha_name = format!("{}.sha256", asset.name);
    let sha256_url = rel
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(&sha_name))
        .map(|a| a.browser_download_url.clone());
    Ok(Some(UpdateInfo {
        version: rel.tag_name.trim().trim_start_matches(['v', 'V']).to_string(),
        asset_name: asset.name.clone(),
        download_url: asset.browser_download_url.clone(),
        sha256_url,
        asset_size: asset.size,
    }))
}

fn download_and_swap(
    info: &UpdateInfo,
    on_event: &(dyn Fn(UpdateEvent) + Send),
) -> Result<(), String> {
    let tmp_dir = std::env::temp_dir().join(format!("Sonic3DViewer_update_{}", info.version));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
    let asset_path = tmp_dir.join(&info.asset_name);
    let hint = info.asset_size;
    let bytes = http_get(&info.download_url, false, &|done, total| {
        let t = if total > 0 { total } else { hint };
        if t > 0 {
            on_event(UpdateEvent::Progress((done as f32 / t as f32).clamp(0.0, 1.0)));
        }
    })?;
    File::create(&asset_path)
        .and_then(|mut f| f.write_all(&bytes))
        .map_err(|e| e.to_string())?;

    if let Some(ref sha_url) = info.sha256_url {
        if let Ok(sb) = http_get(sha_url, false, &|_, _| {}) {
            if let Some(exp) = std::str::from_utf8(&sb)
                .ok()
                .and_then(|s| s.split_whitespace().next())
                .filter(|t| t.len() == 64 && t.chars().all(|c| c.is_ascii_hexdigit()))
            {
                let out = std::process::Command::new("powershell")
                    .args([
                        "-NoProfile",
                        "-Command",
                        &format!(
                            "(Get-FileHash -LiteralPath '{}' -Algorithm SHA256).Hash.ToLower()",
                            asset_path.to_string_lossy().replace('\'', "''")
                        ),
                    ])
                    .output()
                    .map_err(|e| e.to_string())?;
                if String::from_utf8_lossy(&out.stdout).trim().to_ascii_lowercase()
                    != exp.to_ascii_lowercase()
                {
                    let _ = fs::remove_dir_all(&tmp_dir);
                    return Err("SHA-256 verification failed".into());
                }
            }
        }
    }

    on_event(UpdateEvent::Installing);
    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    spawn_swap_script(&asset_path, &current_exe, &tmp_dir)?;
    Ok(())
}

#[cfg(windows)]
fn spawn_swap_script(downloaded: &Path, target_exe: &Path, tmp_dir: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    let esc = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let pid = std::process::id();
    let script_path = tmp_dir.join("apply_update.ps1");
    let is_zip = downloaded
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    let prep = if is_zip {
        format!(
            "Expand-Archive -LiteralPath '{}' -DestinationPath '{}\\x' -Force\n$newExe = (Get-ChildItem '{}\\x' -Recurse -Filter '*.exe' | Select-Object -First 1).FullName",
            esc(downloaded),
            esc(tmp_dir),
            esc(tmp_dir)
        )
    } else {
        format!("$newExe = '{}'", esc(downloaded))
    };
    let script = format!(
        "$ErrorActionPreference = 'SilentlyContinue'\nfor ($i=0; $i -lt 40; $i++) {{ if (-not (Get-Process -Id {pid} -ErrorAction SilentlyContinue)) {{ break }}; Start-Sleep -Milliseconds 200 }}\n{prep}\n$targetExe = '{target}'\nif ($newExe -and (Test-Path $newExe)) {{\n  $bak = \"$targetExe.bak\"\n  if (Test-Path $targetExe) {{ Copy-Item -LiteralPath $targetExe -Destination $bak -Force }}\n  for ($i=0; $i -lt 20; $i++) {{\n    try {{ Copy-Item -LiteralPath $newExe -Destination $targetExe -Force -ErrorAction Stop; Remove-Item -LiteralPath $bak -Force; break }} catch {{ Start-Sleep -Milliseconds 250 }}\n  }}\n  Start-Process -FilePath $targetExe\n}}\nStart-Sleep -Milliseconds 600\nRemove-Item -LiteralPath '{tmp}' -Recurse -Force\n",
        pid = pid,
        prep = prep,
        target = esc(target_exe),
        tmp = esc(tmp_dir),
    );
    fs::write(&script_path, script).map_err(|e| e.to_string())?;
    std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            script_path.to_str().unwrap_or_default(),
        ])
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(not(windows))]
fn spawn_swap_script(_d: &Path, _t: &Path, _tmp: &Path) -> Result<(), String> {
    Err("Windows-only".into())
}

#[cfg(windows)]
fn http_get(
    url: &str,
    is_json_api: bool,
    on_progress: &dyn Fn(u64, u64),
) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY,
        WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS, WINHTTP_QUERY_CONTENT_LENGTH,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    };

    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let rest = url.strip_prefix("https://").ok_or("HTTPS required")?;
    let (host_port, path_part) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().unwrap_or(443)),
        None => (host_port, 443),
    };

    unsafe {
        let ua = wide(&format!("3DSonicViewer/{}", CURRENT_VERSION));
        let hs = WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        );
        if hs.is_null() {
            return Err("WinHttpOpen failed".into());
        }
        WinHttpSetTimeouts(hs, 8000, 8000, 15000, 60000);
        let redir: u32 = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
        WinHttpSetOption(
            hs,
            WINHTTP_OPTION_REDIRECT_POLICY,
            &redir as *const _ as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
        let hw = wide(host);
        let hc = WinHttpConnect(hs, hw.as_ptr(), port, 0);
        if hc.is_null() {
            WinHttpCloseHandle(hs);
            return Err("Connect failed".into());
        }
        let vw = wide("GET");
        let pw = wide(path_part);
        let hr = WinHttpOpenRequest(
            hc,
            vw.as_ptr(),
            pw.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if hr.is_null() {
            WinHttpCloseHandle(hc);
            WinHttpCloseHandle(hs);
            return Err("Request failed".into());
        }
        let hdr = wide(if is_json_api {
            "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n"
        } else {
            "Accept: application/octet-stream\r\n"
        });
        let ok = WinHttpSendRequest(
            hr,
            hdr.as_ptr(),
            (hdr.len() - 1) as u32,
            std::ptr::null(),
            0,
            0,
            0,
        ) != 0
            && WinHttpReceiveResponse(hr, std::ptr::null_mut()) != 0;
        if !ok {
            WinHttpCloseHandle(hr);
            WinHttpCloseHandle(hc);
            WinHttpCloseHandle(hs);
            return Err("Failed to reach GitHub".into());
        }
        let mut status = 0u32;
        let mut sz = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            hr,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut status as *mut _ as *mut _,
            &mut sz,
            std::ptr::null_mut(),
        );
        if status >= 400 {
            WinHttpCloseHandle(hr);
            WinHttpCloseHandle(hc);
            WinHttpCloseHandle(hs);
            return Err(format!("HTTP {}", status));
        }
        let mut cl = 0u32;
        let mut csz = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            hr,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut cl as *mut _ as *mut _,
            &mut csz,
            std::ptr::null_mut(),
        );
        let total = cl as u64;
        let mut data = Vec::with_capacity(if total > 0 && total < 64 * 1024 * 1024 {
            total as usize
        } else {
            4096
        });
        loop {
            let mut avail = 0u32;
            if WinHttpQueryDataAvailable(hr, &mut avail) == 0 || avail == 0 {
                break;
            }
            let st = data.len();
            data.resize(st + avail as usize, 0);
            let mut read = 0u32;
            if WinHttpReadData(hr, data[st..].as_mut_ptr() as *mut _, avail, &mut read) == 0 {
                WinHttpCloseHandle(hr);
                WinHttpCloseHandle(hc);
                WinHttpCloseHandle(hs);
                return Err("Download interrupted".into());
            }
            data.truncate(st + read as usize);
            on_progress(data.len() as u64, total);
        }
        WinHttpCloseHandle(hr);
        WinHttpCloseHandle(hc);
        WinHttpCloseHandle(hs);
        Ok(data)
    }
}

#[cfg(not(windows))]
fn http_get(_u: &str, _j: bool, _p: &dyn Fn(u64, u64)) -> Result<Vec<u8>, String> {
    Err("Windows-only".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sonic_semver() {
        assert!(is_newer_version("v1.2.0", "1.1.0"));
        assert!(!is_newer_version("v1.1.0", "1.1.0"));
        assert!(!is_newer_version("v1.0.9", "1.1.0"));
    }
}
