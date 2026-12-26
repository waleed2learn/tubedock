use crate::engine::{apply_child_path, EngineEvent, ThumbData};
use serde_json::Value;
use std::io::Read;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Clone, Debug, Default)]
pub struct PlaylistEntry {
    /// 1-based position in the original playlist.
    pub index: usize,
    pub title: String,
    /// True when yt-dlp already knows the entry cannot be played.
    pub unavailable: bool,
}

#[derive(Clone, Debug, Default)]
pub struct MediaInfo {
    pub title: String,
    pub uploader: Option<String>,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
    pub extractor: Option<String>,
    pub entries: Option<usize>,
    pub playlist_items: Vec<PlaylistEntry>,
    pub is_playlist: bool,
    pub live: bool,
    pub view_count: Option<u64>,
    #[allow(dead_code)]
    pub webpage_url: String,
}

impl MediaInfo {
    pub fn is_playlist(&self) -> bool {
        self.is_playlist
    }

    /// Short one-line summary like "YouTube · 12:34 · 1.2M views".
    pub fn facts(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(ext) = &self.extractor {
            parts.push(ext.clone());
        }
        if self.live {
            parts.push("LIVE".into());
        } else if let Some(d) = self.duration {
            if d > 0.0 {
                parts.push(fmt_duration(d));
            }
        }
        if let Some(v) = self.view_count {
            parts.push(format!("{} views", fmt_count(v)));
        }
        parts.join("  ·  ")
    }
}

pub fn fmt_duration(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

pub fn fmt_count(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.1}B", n as f64 / 1e9)
    } else if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1e6)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1e3)
    } else {
        n.to_string()
    }
}

pub fn fmt_bytes(bytes: f64) -> String {
    if bytes < 0.0 || !bytes.is_finite() {
        return "—".into();
    }
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes;
    let mut i = 0;
    while v >= 1000.0 && i < UNITS.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 {
        format!("{v:.0} {}", UNITS[i])
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

pub fn fmt_speed(bps: f64) -> String {
    if bps <= 0.0 || !bps.is_finite() {
        return "—".into();
    }
    format!("{}/s", fmt_bytes(bps))
}

/// Kick off a metadata lookup in the background. The result arrives as
/// `EngineEvent::Meta { req, .. }`.
pub fn spawn_meta(tx: Sender<EngineEvent>, req: u64, ytdlp: String, url: String, playlist: bool) {
    thread::spawn(move || {
        let result = fetch_meta(&ytdlp, &url, playlist);
        let _ = tx.send(EngineEvent::Meta { req, result });
    });
}

/// Hard ceiling for a metadata lookup; yt-dlp can otherwise sit on a
/// throttled/bot-checked page for minutes.
const META_TIMEOUT: Duration = Duration::from_secs(60);

fn fetch_meta(ytdlp: &str, url: &str, playlist: bool) -> Result<MediaInfo, String> {
    let pid = Arc::new(AtomicU32::new(0));
    let (out_tx, out_rx) = channel();
    {
        let pid = pid.clone();
        let ytdlp = ytdlp.to_string();
        let url = url.to_string();
        thread::spawn(move || {
            let mut cmd = Command::new(&ytdlp);
            apply_child_path(&mut cmd);
            cmd.args([
                "-J",
                "--flat-playlist",
                "--no-warnings",
                "--skip-download",
                "--socket-timeout",
                "15",
                "--retries",
                "2",
                if playlist { "--yes-playlist" } else { "--no-playlist" },
                &url,
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::piped())
            .stdout(Stdio::piped());
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                cmd.process_group(0);
            }
            match cmd.spawn() {
                Ok(child) => {
                    pid.store(child.id(), Ordering::SeqCst);
                    let _ = out_tx.send(child.wait_with_output());
                }
                Err(e) => {
                    let _ = out_tx.send(Err(e));
                }
            }
        });
    }

    let output: Output = match out_rx.recv_timeout(META_TIMEOUT) {
        Ok(Ok(out)) => out,
        Ok(Err(e)) => return Err(format!("Could not run `{ytdlp}`: {e}")),
        Err(_) => {
            // Kill the whole process group (yt-dlp may spawn children).
            let p = pid.load(Ordering::SeqCst);
            if p > 0 {
                let _ = Command::new("kill")
                    .args(["-TERM", &format!("-{p}")])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            return Err("Reading this link took too long. Check your connection and try again.".into());
        }
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let value = parse_json(&stdout).ok_or_else(|| {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let line = stderr
            .lines()
            .rev()
            .find(|l| l.trim_start().starts_with("ERROR:"))
            .unwrap_or("yt-dlp could not read that URL");
        crate::engine::friendly_error(line)
    })?;
    Ok(info_from_json(&value))
}

fn parse_json(stdout: &str) -> Option<Value> {
    let accept = |v: Value| -> Option<Value> {
        // yt-dlp prints `null` when extraction fails; an object with a title
        // (or playlist entries) is a real answer.
        if v.is_object() && (v.get("title").is_some() || v.get("entries").is_some()) {
            Some(v)
        } else {
            None
        }
    };
    if let Some(v) = serde_json::from_str::<Value>(stdout.trim()).ok().and_then(accept) {
        return Some(v);
    }
    for line in stdout.lines().rev() {
        let line = line.trim();
        if line.starts_with('{') {
            if let Some(v) = serde_json::from_str::<Value>(line).ok().and_then(accept) {
                return Some(v);
            }
        }
    }
    None
}

fn pick_thumb(v: &Value) -> Option<String> {
    // yt-dlp's top-level `thumbnail` is the one it considers best and is known
    // to exist (for YouTube it carries signed query parameters).
    if let Some(t) = v["thumbnail"].as_str() {
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    if let Some(arr) = v["thumbnails"].as_array() {
        let urls: Vec<&str> = arr
            .iter()
            .rev()
            .filter_map(|t| t["url"].as_str())
            .filter(|u| !u.is_empty())
            .collect();
        // YouTube lists `maxresdefault.*` even for videos that lack it (404).
        if let Some(t) = urls.iter().find(|u| !u.contains("maxresdefault")) {
            return Some(t.to_string());
        }
        if let Some(t) = urls.first() {
            return Some(t.to_string());
        }
    }
    None
}

fn info_from_json(v: &Value) -> MediaInfo {
    let is_playlist = v["_type"].as_str() == Some("playlist");
    let entries_arr = v["entries"].as_array();
    let mut playlist_items: Vec<PlaylistEntry> = Vec::new();
    if is_playlist {
        if let Some(arr) = entries_arr {
            for (pos, e) in arr.iter().enumerate() {
                // In flat playlists yt-dlp can omit playlist_index; the array
                // order is the original playlist order.
                let idx = e["playlist_index"]
                    .as_u64()
                    .map(|n| n.max(1) as usize)
                    .unwrap_or(pos + 1);
                let raw_title = e["title"].as_str().map(str::trim).unwrap_or("");
                let title = if raw_title.is_empty() {
                    format!("Video {idx}")
                } else {
                    raw_title.to_string()
                };
                let lower = title.to_lowercase();
                let unavailable = matches!(
                    raw_title,
                    "[Deleted video]" | "[Private video]" | "[Unavailable video]"
                ) || lower.contains("video unavailable")
                    || lower.contains("private video")
                    || lower.contains("deleted video");
                playlist_items.push(PlaylistEntry {
                    index: idx,
                    title,
                    unavailable,
                });
            }
        }
    }
    let entries = if is_playlist {
        let count = entries_arr.map(|a| a.len()).unwrap_or(0);
        let declared = v["playlist_count"].as_u64().map(|n| n as usize).unwrap_or(0);
        Some(count.max(declared)).filter(|n| *n > 0)
    } else {
        None
    };

    let mut thumbnail = pick_thumb(v);
    if thumbnail.is_none() {
        if let Some(first) = entries_arr.and_then(|a| a.first()) {
            thumbnail = pick_thumb(first);
        }
    }

    let str_field = |k: &str| -> Option<String> {
        v[k].as_str()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };

    MediaInfo {
        title: str_field("title").unwrap_or_else(|| "Untitled".into()),
        uploader: str_field("uploader")
            .or_else(|| str_field("channel"))
            .or_else(|| str_field("playlist_uploader")),
        duration: v["duration"].as_f64(),
        thumbnail,
        extractor: str_field("extractor_key").or_else(|| str_field("extractor")),
        entries,
        playlist_items,
        is_playlist,
        live: matches!(
            v["live_status"].as_str(),
            Some("is_live") | Some("is_upcoming")
        ),
        view_count: v["view_count"].as_u64(),
        webpage_url: str_field("webpage_url")
            .or_else(|| str_field("original_url"))
            .unwrap_or_default(),
    }
}

/// Fetch and decode a thumbnail in the background, then report it as
/// `EngineEvent::Thumb`.
pub fn spawn_thumb(tx: Sender<EngineEvent>, req: u64, url: String) {
    thread::spawn(move || {
        let result = fetch_thumb(&url);
        let _ = tx.send(EngineEvent::Thumb { req, result });
    });
}

fn fetch_thumb(url: &str) -> Result<ThumbData, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout(Duration::from_secs(12))
        .user_agent("Mozilla/5.0 (X11; Linux x86_64) TubeDock/0.1")
        .build();
    let resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let mut bytes: Vec<u8> = Vec::new();
    resp.into_reader()
        .take(10 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
    let mut rgba = img.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    if w > 720 {
        let nh = (h as f32 * (720.0 / w as f32)).round().max(1.0) as u32;
        rgba = image::imageops::resize(&rgba, 720, nh, image::imageops::FilterType::Triangle);
    }
    Ok(ThumbData {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlist_metadata_keeps_order_and_flags_unavailable() {
        let v: Value = serde_json::from_str(
            r#"{
                "_type": "playlist",
                "title": "My Course",
                "playlist_count": 5,
                "entries": [
                    {"id": "a", "title": "Intro", "duration": 30},
                    {"id": "b", "title": "[Private video]"},
                    {"id": "c", "title": "Install"}
                ]
            }"#,
        )
        .unwrap();
        let info = info_from_json(&v);
        assert!(info.is_playlist());
        assert_eq!(info.title, "My Course");
        assert_eq!(info.entries, Some(5));
        assert_eq!(info.playlist_items.len(), 3);
        let indexes: Vec<usize> = info.playlist_items.iter().map(|e| e.index).collect();
        assert_eq!(indexes, vec![1, 2, 3]);
        assert!(!info.playlist_items[0].unavailable);
        assert!(info.playlist_items[1].unavailable);
        assert!(!info.playlist_items[2].unavailable);
    }

    #[test]
    fn playlist_metadata_uses_explicit_index_and_default_title() {
        let v: Value = serde_json::from_str(
            r#"{
                "_type": "playlist",
                "title": "Late",
                "entries": [
                    {"title": "Second", "playlist_index": 2},
                    {"title": ""}
                ]
            }"#,
        )
        .unwrap();
        let info = info_from_json(&v);
        assert_eq!(info.playlist_items[0].index, 2);
        assert_eq!(info.playlist_items[1].index, 2);
        assert_eq!(info.playlist_items[1].title, "Video 2");
        assert_eq!(info.entries, Some(2));
    }

    #[test]
    fn single_video_is_not_a_playlist() {
        let v: Value = serde_json::from_str(
            r#"{"id": "abc", "title": "A video", "duration": 61.2}"#,
        )
        .unwrap();
        let info = info_from_json(&v);
        assert!(!info.is_playlist());
        assert!(info.playlist_items.is_empty());
        assert_eq!(info.entries, None);
        assert_eq!(info.title, "A video");
    }
}
