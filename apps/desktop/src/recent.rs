use crate::i18n::Language;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use sonic_core::{FrameRateLimit, ThemeMode};
use std::path::{Path, PathBuf};

const CURRENT_PREFS_VERSION: u32 = 3;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppPrefs {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub paths: Vec<PathBuf>,
    #[serde(default)]
    pub language: Language,
    #[serde(default = "default_theme")]
    pub theme: ThemeMode,
    #[serde(default)]
    pub fps_limit: FrameRateLimit,
}

fn default_theme() -> ThemeMode {
    ThemeMode::Dark
}

impl Default for AppPrefs {
    fn default() -> Self {
        Self {
            version: CURRENT_PREFS_VERSION,
            paths: Vec::new(),
            language: Language::English,
            theme: ThemeMode::Dark,
            fps_limit: FrameRateLimit::Unlimited,
        }
    }
}

impl AppPrefs {
    fn store_path() -> Option<PathBuf> {
        let dirs = ProjectDirs::from("com", "Sonic3D", "3D Sonic Viewer")?;
        let dir = dirs.config_dir();
        let _ = std::fs::create_dir_all(dir);
        Some(dir.join("prefs.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::store_path() else {
            return Self::default();
        };
        let mut prefs: Self = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

        // Migrate older defaults cleanly to Dark + smooth VSync while preserving recent files & language
        if prefs.version < CURRENT_PREFS_VERSION {
            prefs.version = CURRENT_PREFS_VERSION;
            prefs.theme = ThemeMode::Dark;
            prefs.fps_limit = FrameRateLimit::Unlimited;
            prefs.save();
        }
        prefs
    }

    pub fn push_recent(&mut self, path: &Path) {
        let pb = path.to_path_buf();
        self.paths.retain(|p| p != &pb);
        self.paths.insert(0, pb);
        self.paths.truncate(12);
        self.save();
    }

    pub fn remove_recent(&mut self, path: &Path) {
        self.paths.retain(|p| p != path);
        if let Some(thumb) = Self::thumb_path_for(path) {
            let _ = std::fs::remove_file(thumb);
        }
        self.save();
    }

    pub fn clear_recents(&mut self) {
        for p in &self.paths {
            if let Some(thumb) = Self::thumb_path_for(p) {
                let _ = std::fs::remove_file(thumb);
            }
        }
        if let Some(dir) = Self::thumbs_dir() {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        self.paths.clear();
        self.save();
    }

    pub fn thumbs_dir() -> Option<PathBuf> {
        let dirs = ProjectDirs::from("com", "Sonic3D", "3D Sonic Viewer")?;
        let dir = dirs.data_local_dir().join("thumbs");
        let _ = std::fs::create_dir_all(&dir);
        Some(dir)
    }

    pub fn thumb_path_for(path: &Path) -> Option<PathBuf> {
        let dir = Self::thumbs_dir()?;
        let key = path.to_string_lossy().to_lowercase();
        let hash = fnv1a_64(key.as_bytes());
        Some(dir.join(format!("{hash:016x}.png")))
    }

    pub fn save_thumbnail(path: &Path, png_bytes: &[u8]) -> Option<PathBuf> {
        let out = Self::thumb_path_for(path)?;
        std::fs::write(&out, png_bytes).ok()?;
        Some(out)
    }

    pub fn save(&self) {
        let Some(path) = Self::store_path() else {
            return;
        };
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}
