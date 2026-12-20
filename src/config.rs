use crate::engine::{Container, Preset};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Accent themes the user can pick from in Settings.
pub const ACCENTS: [(&str, [u8; 3], [u8; 3]); 4] = [
    ("Indigo", [86, 134, 255], [147, 112, 255]),
    ("Teal", [32, 201, 181], [56, 160, 255]),
    ("Rose", [255, 92, 141], [255, 145, 92]),
    ("Amber", [255, 176, 64], [255, 110, 80]),
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub download_dir: String,
    pub filename_template: String,
    pub preset: Preset,
    pub container: Container,
    pub concurrency: usize,

    // option toggles
    pub playlist: bool,
    pub number_playlist: bool,
    pub subtitles: bool,
    pub auto_subs: bool,
    pub embed_thumb: bool,
    pub embed_meta: bool,
    pub sponsorblock: bool,

    // advanced
    pub custom_format: String,
    pub cookie_browser: String,
    pub rate_limit: String,
    pub proxy: String,
    pub extra_args: String,
    pub ytdlp_path: String,
    pub ffmpeg_path: String,
    pub accent: usize,
}

impl Default for Config {
    fn default() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let downloads = dirs::download_dir()
            .filter(|p| p.is_dir())
            .unwrap_or_else(|| home.join("Downloads"));
        Self {
            download_dir: downloads.to_string_lossy().to_string(),
            filename_template: "%(title)s [%(id)s].%(ext)s".into(),
            preset: Preset::P1080,
            container: Container::Auto,
            concurrency: 2,
            playlist: true,
            number_playlist: true,
            subtitles: false,
            auto_subs: false,
            embed_thumb: true,
            embed_meta: true,
            sponsorblock: false,
            custom_format: "bv*[height<=1080]+ba/b[height<=1080]/b".into(),
            cookie_browser: String::new(),
            rate_limit: String::new(),
            proxy: String::new(),
            extra_args: String::new(),
            ytdlp_path: "yt-dlp".into(),
            ffmpeg_path: "ffmpeg".into(),
            accent: 0,
        }
    }
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("tubedock").join("config.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, text);
        }
    }
}
