use crate::media::MediaInfo;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub type JobId = u64;

const PROG_MARK: &str = "##TD_PROG##";

fn temp_dir_for_job(id: JobId) -> PathBuf {
    std::env::temp_dir().join(format!("tubedock-{}-{}", std::process::id(), id))
}

/// Ask the whole process group to stop. Negative pid targets the group
/// created by `process_group(0)` in `spawn_lines`.
fn signal_group(pid: u32) {
    let _ = Command::new("kill")
        .arg("-TERM")
        .arg(format!("-{pid}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Stop a playlist after this many consecutive items fail with HTTP 403
/// (e.g. YouTube refusing the media URLs) instead of trying every remaining
/// entry.
const MAX_CONSECUTIVE_403: usize = 5;

// ───────────────────────────── Choices ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Preset {
    Best,
    P2160,
    P1440,
    P1080,
    P720,
    P480,
    Mp3,
    M4a,
    Custom,
}

impl Default for Preset {
    fn default() -> Self {
        Preset::P1080
    }
}

impl Preset {
    pub const ALL: [Preset; 9] = [
        Preset::Best,
        Preset::P2160,
        Preset::P1440,
        Preset::P1080,
        Preset::P720,
        Preset::P480,
        Preset::Mp3,
        Preset::M4a,
        Preset::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Best => "Best",
            Preset::P2160 => "2160p",
            Preset::P1440 => "1440p",
            Preset::P1080 => "1080p",
            Preset::P720 => "720p",
            Preset::P480 => "480p",
            Preset::Mp3 => "MP3",
            Preset::M4a => "M4A",
            Preset::Custom => "Custom",
        }
    }

    pub fn is_audio(self) -> bool {
        matches!(self, Preset::Mp3 | Preset::M4a)
    }

    /// Short human description used on job cards.
    pub fn summary(self, container: Container) -> String {
        match self {
            Preset::Mp3 => "MP3 · 320 kbps audio".into(),
            Preset::M4a => "M4A audio".into(),
            Preset::Custom => "Custom format".into(),
            other => {
                let c = container.label();
                if other == Preset::Best {
                    format!("Best quality · {c}")
                } else {
                    format!("{} · {c}", other.label())
                }
            }
        }
    }

    fn format(self, custom: &str) -> String {
        match self {
            Preset::Best => "bv*+ba/b".into(),
            Preset::P2160 => "bv*[height<=2160]+ba/b[height<=2160]/b".into(),
            Preset::P1440 => "bv*[height<=1440]+ba/b[height<=1440]/b".into(),
            Preset::P1080 => "bv*[height<=1080]+ba/b[height<=1080]/b".into(),
            Preset::P720 => "bv*[height<=720]+ba/b[height<=720]/b".into(),
            Preset::P480 => "bv*[height<=480]+ba/b[height<=480]/b".into(),
            Preset::Mp3 | Preset::M4a => "ba/b".into(),
            Preset::Custom => {
                if custom.trim().is_empty() {
                    "bv*+ba/b".into()
                } else {
                    custom.trim().to_string()
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Container {
    Auto,
    Mp4,
    Mkv,
    Webm,
}

impl Default for Container {
    fn default() -> Self {
        Container::Auto
    }
}

impl Container {
    pub const ALL: [Container; 4] = [Container::Auto, Container::Mp4, Container::Mkv, Container::Webm];

    pub fn label(self) -> &'static str {
        match self {
            Container::Auto => "Auto",
            Container::Mp4 => "MP4",
            Container::Mkv => "MKV",
            Container::Webm => "WEBM",
        }
    }

    fn ext(self) -> Option<&'static str> {
        match self {
            Container::Auto => None,
            Container::Mp4 => Some("mp4"),
            Container::Mkv => Some("mkv"),
            Container::Webm => Some("webm"),
        }
    }
}

// ───────────────────────────── Requests ─────────────────────────────

#[derive(Clone, Debug)]
pub struct DownloadRequest {
    pub id: JobId,
    pub url: String,
    pub preset: Preset,
    pub container: Container,
    pub custom_format: String,
    pub playlist: bool,
    pub subtitles: bool,
    pub auto_subs: bool,
    pub embed_thumb: bool,
    pub embed_meta: bool,
    pub sponsorblock: bool,
    pub out_dir: PathBuf,
    /// Sanitized folder name used for playlist downloads (one folder for all
    /// videos in the playlist). `None` for single videos.
    pub playlist_dir: Option<String>,
    /// Prefix playlist files with `001 - `, `002 - ` … in playlist order.
    pub number_playlist: bool,
    pub filename_tpl: String,
    pub cookie_browser: String,
    pub rate_limit: String,
    pub proxy: String,
    pub extra_args: String,
    pub ytdlp: String,
    pub ffmpeg: String,
}

impl DownloadRequest {
    /// Per-job scratch directory: temporary fragments and `.part` files live
    /// here and are removed when the job ends, keeping the destination folder
    /// clean even after a cancel or crash.
    pub fn temp_dir(&self) -> PathBuf {
        temp_dir_for_job(self.id)
    }

    /// Absolute folder the finished files land in.
    pub fn base_out_dir(&self) -> PathBuf {
        let base = if self.out_dir.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            self.out_dir.clone()
        };
        let base = if base.is_absolute() {
            base
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(&base))
                .unwrap_or(base)
        };
        match &self.playlist_dir {
            Some(folder) => base.join(sanitize_component(folder)),
            None => base,
        }
    }

    /// The exact argv handed to yt-dlp (minus the binary itself).
    pub fn args(&self) -> Vec<String> {
        let mut a: Vec<String> = vec![
            "--newline".into(),
            "--no-colors".into(),
            "--progress".into(),
            "--progress-delta".into(),
            "0.25".into(),
            "--progress-template".into(),
            format!(
                "download:{PROG_MARK}%(progress.status)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s"
            ),
            "--trim-filenames".into(),
            "150".into(),
            "-N".into(),
            "4".into(),
        ];

        // Format selection
        let audio = self.preset.is_audio();
        a.push("-f".into());
        a.push(self.preset.format(&self.custom_format));

        if audio {
            let codec = if self.preset == Preset::M4a { "m4a" } else { "mp3" };
            a.push("-x".into());
            a.push("--audio-format".into());
            a.push(codec.into());
            if codec == "mp3" {
                a.push("--audio-quality".into());
                a.push("0".into());
            }
        } else if let Some(ext) = self.container.ext() {
            a.push("--merge-output-format".into());
            a.push(ext.into());
        }

        // Playlist handling
        a.push(if self.playlist { "--yes-playlist" } else { "--no-playlist" }.into());
        if self.playlist_dir.is_some() {
            // Keep going when a video in the playlist is unavailable/private;
            // the job tracks per-item failures instead of aborting.
            a.push("--ignore-errors".into());
        }

        // Subtitles (video only)
        if !audio && self.subtitles {
            a.push("--embed-subs".into());
            a.push("--sub-langs".into());
            a.push("en.*,en,orig".into());
            if self.auto_subs {
                a.push("--write-auto-subs".into());
            }
        }

        // Post-processing
        if self.embed_thumb {
            a.push("--embed-thumbnail".into());
            if !audio {
                a.push("--convert-thumbnails".into());
                a.push("jpg".into());
            }
        }
        if self.embed_meta {
            a.push("--embed-metadata".into());
        }
        if self.sponsorblock && !audio {
            a.push("--sponsorblock-remove".into());
            a.push("default".into());
        }

        // Output paths: final files go to the destination folder (or the
        // playlist folder), intermediates stay in a per-job temp directory.
        let mut tpl = self.filename_tpl.trim().to_string();
        if tpl.is_empty() {
            tpl = "%(title)s [%(id)s].%(ext)s".into();
        }
        if !tpl.contains("%(ext)s") {
            tpl = format!("{}.%(ext)s", tpl.trim_end_matches('.'));
        }
        let is_playlist = self.playlist_dir.is_some();
        if is_playlist && self.number_playlist {
            // playlist_index is yt-dlp's 1-based original playlist position, so
            // numbering stays stable regardless of download order or
            // concurrency, and duplicate titles cannot collide.
            tpl = "%(playlist_index)03d - %(title)s.%(ext)s".into();
        }
        a.push("-P".into());
        a.push(format!("home:{}", self.base_out_dir().to_string_lossy()));
        a.push("-P".into());
        a.push(format!("temp:{}", self.temp_dir().to_string_lossy()));
        a.push("-o".into());
        a.push(tpl);

        // Network / auth
        let cb = self.cookie_browser.trim();
        if !cb.is_empty() && cb != "none" {
            a.push("--cookies-from-browser".into());
            a.push(cb.into());
        }
        let rl = self.rate_limit.trim();
        if !rl.is_empty() {
            a.push("--limit-rate".into());
            a.push(rl.into());
        }
        let px = self.proxy.trim();
        if !px.is_empty() {
            a.push("--proxy".into());
            a.push(px.into());
        }

        // ffmpeg location
        let ff = self.ffmpeg.trim();
        if !ff.is_empty() && ff != "ffmpeg" {
            a.push("--ffmpeg-location".into());
            a.push(ff.into());
        }

        // User's extra flags
        for tok in split_args(&self.extra_args) {
            a.push(tok);
        }

        a.push("--".into());
        a.push(self.url.clone());
        a
    }
}

/// Turn an arbitrary title into a safe single path component (used for the
/// playlist folder). Slashes, control characters and filesystem-reserved
/// characters are replaced, surrounding dots/spaces are trimmed and the result
/// is length-limited so it can never fail with ENAMETOOLONG or EINVAL.
pub fn sanitize_component(name: &str) -> String {
    let mut out = String::new();
    let mut last_space = false;
    for ch in name.chars() {
        let c = match ch {
            '\0'..='\u{1f}' | '\u{7f}' => ' ',
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c => c,
        };
        if c.is_whitespace() {
            if !last_space && !out.is_empty() {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(c);
            last_space = false;
        }
    }
    let mut s: String = out.trim().trim_matches(|c| c == '.' || c == ' ').to_string();
    if s.chars().count() > 120 {
        s = s.chars().take(120).collect::<String>().trim_end().to_string();
        s = s.trim_end_matches('.').trim_end().to_string();
    }
    if s.is_empty() || s == "." || s == ".." {
        s = "Playlist".to_string();
    }
    s
}

/// Small shell-like tokenizer that honours single and double quotes.
fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    for ch in s.chars() {
        match (quote, ch) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => {
                cur.push(c);
                has = true;
            }
            (None, '"') | (None, '\'') => {
                quote = Some(ch);
                has = true;
            }
            (None, c) if c.is_whitespace() => {
                if has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            (None, c) => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        out.push(cur);
    }
    out
}

// ───────────────────────────── Events ─────────────────────────────

#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub percent: f32,
    pub downloaded: f64,
    pub total: f64,
    pub speed: f64,
    pub eta: f64,
}

#[derive(Clone, Debug)]
pub enum Outcome {
    Success { path: Option<String> },
    Failed(String),
    Cancelled,
    Paused,
}

#[derive(Clone, Debug)]
pub struct ThumbData {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct Deps {
    pub ytdlp_version: Option<String>,
    pub ffmpeg_version: Option<String>,
    /// A JavaScript runtime yt-dlp can use for YouTube's JS challenges.
    /// yt-dlp enables only Deno by default; Node 22+ is not counted here
    /// because TubeDock does not pass `--js-runtimes node`.
    pub js_runtime: Option<String>,
}

#[derive(Debug)]
pub enum EngineEvent {
    Started(JobId),
    Progress {
        id: JobId,
        p: Progress,
    },
    Phase {
        id: JobId,
        text: String,
    },
    /// A playlist item started downloading (1-based original playlist index).
    ItemStarted {
        id: JobId,
        index: usize,
        total: usize,
    },
    ItemDone {
        id: JobId,
        index: usize,
        file: Option<String>,
        already: bool,
    },
    ItemFailed {
        id: JobId,
        index: usize,
        error: String,
    },
    Log {
        id: JobId,
        line: String,
    },
    Finished {
        id: JobId,
        outcome: Outcome,
    },
    Meta {
        req: u64,
        result: Result<MediaInfo, String>,
    },
    Thumb {
        req: u64,
        result: Result<ThumbData, String>,
    },
    Deps(Deps),
    UpdateDone(String),
}

// ───────────────────────────── Engine ─────────────────────────────

enum Cmd {
    Add(DownloadRequest),
    Pause(JobId),
    Resume(DownloadRequest),
    Cancel(JobId),
}

struct PendingJob {
    req: DownloadRequest,
    resume: bool,
}

type PidMap = Arc<Mutex<HashMap<JobId, u32>>>;
type FlagSet = Arc<Mutex<HashSet<JobId>>>;

pub struct Engine {
    cmd_tx: Sender<Cmd>,
    pub events: Receiver<EngineEvent>,
    /// Cloneable event sender for metadata / thumbnail / dependency tasks.
    pub evt_tx: Sender<EngineEvent>,
    concurrency: Arc<AtomicUsize>,
}

impl Engine {
    pub fn new(concurrency: usize) -> Self {
        let (cmd_tx, cmd_rx) = channel::<Cmd>();
        let (evt_tx, evt_rx) = channel::<EngineEvent>();
        let pids: PidMap = Arc::new(Mutex::new(HashMap::new()));
        let cancelled: FlagSet = Arc::new(Mutex::new(HashSet::new()));
        let paused: FlagSet = Arc::new(Mutex::new(HashSet::new()));
        let concurrency = Arc::new(AtomicUsize::new(concurrency.max(1)));
        let active = Arc::new(AtomicUsize::new(0));

        let t = evt_tx.clone();
        let c = concurrency.clone();
        thread::spawn(move || {
            manager_loop(cmd_rx, t, pids, cancelled, paused, c, active);
        });

        Self {
            cmd_tx,
            events: evt_rx,
            evt_tx,
            concurrency,
        }
    }

    pub fn enqueue(&self, req: DownloadRequest) {
        let _ = self.cmd_tx.send(Cmd::Add(req));
    }

    pub fn pause(&self, id: JobId) {
        let _ = self.cmd_tx.send(Cmd::Pause(id));
    }

    pub fn resume(&self, req: DownloadRequest) {
        let _ = self.cmd_tx.send(Cmd::Resume(req));
    }

    pub fn cancel(&self, id: JobId) {
        let _ = self.cmd_tx.send(Cmd::Cancel(id));
    }

    pub fn set_concurrency(&self, n: usize) {
        self.concurrency.store(n.max(1), Ordering::SeqCst);
    }
}

fn manager_loop(
    cmd_rx: Receiver<Cmd>,
    tx: Sender<EngineEvent>,
    pids: PidMap,
    cancelled: FlagSet,
    paused: FlagSet,
    concurrency: Arc<AtomicUsize>,
    active: Arc<AtomicUsize>,
) {
    let mut pending: VecDeque<PendingJob> = VecDeque::new();
    let running: Arc<Mutex<HashSet<JobId>>> = Arc::new(Mutex::new(HashSet::new()));

    loop {
        // Drain all queued commands.
        loop {
            match cmd_rx.try_recv() {
                Ok(Cmd::Add(req)) => {
                    let id = req.id;
                    cancelled.lock().unwrap().remove(&id);
                    paused.lock().unwrap().remove(&id);
                    let busy = running.lock().unwrap().contains(&id)
                        || pending.iter().any(|p| p.req.id == id);
                    if !busy {
                        pending.push_back(PendingJob { req, resume: false });
                    }
                }
                Ok(Cmd::Resume(req)) => {
                    let id = req.id;
                    // Only start a resume after the previous worker has
                    // completely stopped; never run two workers for one job.
                    let busy = running.lock().unwrap().contains(&id)
                        || pending.iter().any(|p| p.req.id == id);
                    if busy {
                        continue;
                    }
                    cancelled.lock().unwrap().remove(&id);
                    paused.lock().unwrap().remove(&id);
                    pending.push_back(PendingJob { req, resume: true });
                }
                Ok(Cmd::Pause(id)) => {
                    if let Some(pos) = pending.iter().position(|p| p.req.id == id) {
                        pending.remove(pos);
                        cancelled.lock().unwrap().remove(&id);
                        paused.lock().unwrap().remove(&id);
                        let _ = tx.send(EngineEvent::Finished {
                            id,
                            outcome: Outcome::Paused,
                        });
                    } else if running.lock().unwrap().contains(&id) {
                        paused.lock().unwrap().insert(id);
                        if let Some(pid) = pids.lock().unwrap().get(&id).copied() {
                            signal_group(pid);
                        }
                    }
                }
                Ok(Cmd::Cancel(id)) => {
                    if let Some(pos) = pending.iter().position(|p| p.req.id == id) {
                        let job = pending.remove(pos).unwrap();
                        cancelled.lock().unwrap().remove(&id);
                        paused.lock().unwrap().remove(&id);
                        let _ = std::fs::remove_dir_all(job.req.temp_dir());
                        let _ = tx.send(EngineEvent::Finished {
                            id,
                            outcome: Outcome::Cancelled,
                        });
                    } else if running.lock().unwrap().contains(&id) {
                        cancelled.lock().unwrap().insert(id);
                        if let Some(pid) = pids.lock().unwrap().get(&id).copied() {
                            signal_group(pid);
                        }
                    } else {
                        // A pause confirmation may have raced with cancel/remove:
                        // no worker owns the job any more, so clean up its temp files.
                        let _ = std::fs::remove_dir_all(temp_dir_for_job(id));
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }

        // Start as many jobs as the concurrency limit allows.
        let limit = concurrency.load(Ordering::SeqCst).max(1);
        while active.load(Ordering::SeqCst) < limit {
            let Some(job) = pending.pop_front() else { break };
            let id = job.req.id;
            if running.lock().unwrap().contains(&id) {
                continue;
            }
            if cancelled.lock().unwrap().remove(&id) {
                let _ = std::fs::remove_dir_all(job.req.temp_dir());
                let _ = tx.send(EngineEvent::Finished {
                    id,
                    outcome: Outcome::Cancelled,
                });
                continue;
            }
            if paused.lock().unwrap().remove(&id) {
                let _ = tx.send(EngineEvent::Finished {
                    id,
                    outcome: Outcome::Paused,
                });
                continue;
            }
            active.fetch_add(1, Ordering::SeqCst);
            running.lock().unwrap().insert(id);
            let tx = tx.clone();
            let pids = pids.clone();
            let cancelled = cancelled.clone();
            let paused = paused.clone();
            let active = active.clone();
            let running = running.clone();
            let resume = job.resume;
            thread::spawn(move || {
                let outcome = run_download(job.req, tx.clone(), pids, cancelled, paused, resume);
                running.lock().unwrap().remove(&id);
                active.fetch_sub(1, Ordering::SeqCst);
                let _ = tx.send(EngineEvent::Finished { id, outcome });
            });
        }

        thread::sleep(Duration::from_millis(40));
    }
}

struct TrackedItem {
    index: usize,
    error: Option<String>,
    file: Option<String>,
    already: bool,
}

/// Tracks consecutive playlist items that failed with HTTP 403. Any other
/// outcome (success, a skipped/private entry, or a different error) resets the
/// streak.
#[derive(Default)]
struct FailureStreak {
    consecutive_403: usize,
}

impl FailureStreak {
    fn record(&mut self, raw_error: Option<&str>) -> bool {
        if raw_error.is_some_and(is_403_error) {
            self.consecutive_403 += 1;
        } else {
            self.consecutive_403 = 0;
        }
        self.consecutive_403 >= MAX_CONSECUTIVE_403
    }
}

fn is_403_error(line: &str) -> bool {
    let lower = line.to_lowercase();
    lower.contains("http error 403")
        || lower.contains("403 forbidden")
        || lower.contains("403: forbidden")
}

fn stopped_after_403_message(streak: usize, saved: usize, failed: usize) -> String {
    format!(
        "Stopped after {streak} consecutive HTTP 403 errors ({saved} saved, {failed} failed). Install Deno 2.3+, or try cookies or a VPN."
    )
}

/// Flush the current item, returning true when the playlist should stop early
/// because too many consecutive items failed with HTTP 403.
fn flush_item(
    cur: &mut Option<TrackedItem>,
    tx: &Sender<EngineEvent>,
    id: JobId,
    items_done: &mut usize,
    items_failed: &mut Vec<(usize, String)>,
    streak: &mut FailureStreak,
) -> bool {
    let Some(it) = cur.take() else {
        return false;
    };
    if let Some(err) = it.error {
        let stop = streak.record(Some(&err));
        let friendly = friendly_error(&err);
        items_failed.push((it.index, friendly.clone()));
        let _ = tx.send(EngineEvent::ItemFailed {
            id,
            index: it.index,
            error: friendly,
        });
        stop
    } else {
        streak.record(None);
        *items_done += 1;
        let _ = tx.send(EngineEvent::ItemDone {
            id,
            index: it.index,
            file: it.file,
            already: it.already,
        });
        false
    }
}

/// Lines that mean a playlist entry is being skipped rather than downloaded.
fn is_skipped_line(l: &str) -> bool {
    let lower = l.to_lowercase();
    (lower.starts_with("warning:") || lower.starts_with("error:"))
        && (lower.contains("video unavailable")
            || lower.contains("private video")
            || lower.contains("deleted video")
            || lower.contains("members-only")
            || lower.contains("members only")
            || lower.contains("not available")
            || lower.contains("unavailable video")
            || (lower.contains("skipping") && lower.contains("video")))
}

fn quoted_strings(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(start) = rest.find('"') {
        rest = &rest[start + 1..];
        let Some(end) = rest.find('"') else { break };
        out.push(rest[..end].to_string());
        rest = &rest[end + 1..];
    }
    out
}

/// Parse "Downloading item 3 of 12" → (3, 12).
fn parse_item_line(l: &str) -> Option<(usize, usize)> {
    let rest = l.strip_prefix("[download] Downloading item ")?;
    let mut parts = rest.split_whitespace();
    let n: usize = parts.next()?.parse().ok()?;
    let of = parts.next()?;
    if of != "of" {
        return None;
    }
    let total: usize = parts.next()?.parse().ok()?;
    if n >= 1 && total >= n {
        Some((n, total))
    } else {
        None
    }
}

fn build_child_path(existing: Option<&OsStr>, home: &Path) -> OsString {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for extra in [".local/bin", ".deno/bin", ".cargo/bin", "bin"] {
        let dir = home.join(extra);
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    if let Some(existing) = existing {
        for dir in std::env::split_paths(existing) {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    std::env::join_paths(&dirs)
        .unwrap_or_else(|_| existing.map(OsStr::to_os_string).unwrap_or_default())
}

/// Ensure yt-dlp child processes can see tools installed in common per-user
/// bin folders even when TubeDock was launched from a desktop menu with a
/// minimal PATH. This matters for yt-dlp's JavaScript runtime (Deno), which
/// commonly lives in ~/.deno/bin.
pub(crate) fn apply_child_path(cmd: &mut Command) {
    if let Some(home) = dirs::home_dir() {
        let existing = std::env::var_os("PATH");
        cmd.env("PATH", build_child_path(existing.as_deref(), &home));
    }
}

/// Spawn yt-dlp and return a channel of its output lines. On Unix stdout and
/// stderr share one pipe so per-item errors stay in order with the playlist
/// item they belong to.
fn spawn_lines(req: &DownloadRequest) -> std::io::Result<(Child, Receiver<String>, Vec<thread::JoinHandle<()>>)> {
    let args = req.args();
    let (tx, rx) = channel::<String>();

    #[cfg(unix)]
    {
        use std::os::fd::OwnedFd;
        use std::os::unix::net::UnixStream;
        let (w, r) = UnixStream::pair()?;
        let w2 = w.try_clone()?;
        let mut cmd = Command::new(&req.ytdlp);
        apply_child_path(&mut cmd);
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::from(OwnedFd::from(w)))
            .stderr(Stdio::from(OwnedFd::from(w2)));
        {
            use std::os::unix::process::CommandExt;
            // Own process group so cancelling also stops any child processes.
            cmd.process_group(0);
        }
        let child = cmd.spawn()?;
        drop(cmd);
        let h = thread::spawn(move || {
            for line in BufReader::new(r).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Ok((child, rx, vec![h]))
    }

    #[cfg(not(unix))]
    {
        let mut cmd = Command::new(&req.ytdlp);
        apply_child_path(&mut cmd);
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn()?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let mut handles = Vec::new();
        if let Some(out) = stdout {
            let tx = tx.clone();
            handles.push(thread::spawn(move || {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            }));
        }
        if let Some(err) = stderr {
            let tx = tx.clone();
            handles.push(thread::spawn(move || {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            }));
        }
        drop(tx);
        Ok((child, rx, handles))
    }
}

fn stop_requested(cancelled: &FlagSet, paused: &FlagSet, id: JobId) -> bool {
    cancelled.lock().unwrap().contains(&id) || paused.lock().unwrap().contains(&id)
}

fn terminate_child_group(pid: u32, child: &mut Child) {
    #[cfg(unix)]
    {
        let _ = child;
        signal_group(pid);
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        let _ = child.kill();
    }
}

fn run_download(
    req: DownloadRequest,
    tx: Sender<EngineEvent>,
    pids: PidMap,
    cancelled: FlagSet,
    paused: FlagSet,
    resume: bool,
) -> Outcome {
    let id = req.id;
    let _ = tx.send(EngineEvent::Started(id));

    let tmp = req.temp_dir();
    if !resume {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    if let Err(e) = std::fs::create_dir_all(&tmp) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Outcome::Failed(format!("Could not create a temp folder: {e}"));
    }

    let (mut child, line_rx, reader_handles) = match spawn_lines(&req) {
        Ok(v) => v,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp);
            return Outcome::Failed(format!(
                "Could not start `{}`: {e}. Check the yt-dlp path in Settings.",
                req.ytdlp
            ));
        }
    };

    let pid = child.id();
    pids.lock().unwrap().insert(id, pid);
    // Close the race where pause/cancel arrived after the worker started but
    // before its PID was visible to the manager loop.
    if stop_requested(&cancelled, &paused, id) {
        signal_group(pid);
    }

    let mut last_file: Option<String> = None;
    let mut phase_done = false;
    let mut playlist_started = false;
    let mut cur_item: Option<TrackedItem> = None;
    let mut items_done = 0usize;
    let mut items_failed: Vec<(usize, String)> = Vec::new();
    let mut err_lines: Vec<String> = Vec::new();
    let mut streak = FailureStreak::default();
    let mut stopped_for_403 = false;

    while let Ok(line) = line_rx.recv() {
        if stop_requested(&cancelled, &paused, id) {
            break;
        }
        let raw = line.trim_end_matches(['\r', '\n']);
        if let Some(rest) = raw.strip_prefix(PROG_MARK) {
            if let Some(p) = parse_progress(rest) {
                // A new download pass starts (e.g. next playlist item):
                // clear the lingering "post-processing" phase.
                if phase_done && p.percent <= 0.001 {
                    phase_done = false;
                    let _ = tx.send(EngineEvent::Phase {
                        id,
                        text: "Downloading".into(),
                    });
                }
                let _ = tx.send(EngineEvent::Progress { id, p });
            }
            continue;
        }
        let l = clean_line(raw);
        if l.is_empty() {
            continue;
        }

        if l.starts_with("ERROR:") {
            err_lines.push(l.clone());
            if let Some(it) = &mut cur_item {
                if it.error.is_none() {
                    it.error = Some(l.clone());
                }
            }
        } else if is_skipped_line(&l) {
            if let Some(it) = &mut cur_item {
                if it.error.is_none() {
                    it.error = Some(l.clone());
                }
            }
        }

        if l.starts_with("[download] Downloading playlist:") {
            playlist_started = true;
        } else if let Some((n, total)) = parse_item_line(&l) {
            playlist_started = true;
            // Close the previous item before starting the next one.
            if !stop_requested(&cancelled, &paused, id) {
                if flush_item(
                    &mut cur_item,
                    &tx,
                    id,
                    &mut items_done,
                    &mut items_failed,
                    &mut streak,
                ) {
                    stopped_for_403 = true;
                    terminate_child_group(pid, &mut child);
                    break;
                }
                cur_item = Some(TrackedItem {
                    index: n,
                    error: None,
                    file: None,
                    already: false,
                });
                phase_done = false;
                let _ = tx.send(EngineEvent::ItemStarted {
                    id,
                    index: n,
                    total,
                });
            }
        } else if l.starts_with("[download] Finished downloading playlist:") {
            playlist_started = true;
            if flush_item(
                &mut cur_item,
                &tx,
                id,
                &mut items_done,
                &mut items_failed,
                &mut streak,
            ) {
                stopped_for_403 = true;
            }
            phase_done = false;
        } else if let Some(rest) = l.strip_prefix("[download] Destination: ") {
            let f = rest.trim().to_string();
            if let Some(it) = &mut cur_item {
                it.file = Some(f.clone());
            }
            last_file = Some(f);
            phase_done = false;
            let _ = tx.send(EngineEvent::Phase {
                id,
                text: "Downloading".into(),
            });
        } else if let Some(rest) = l.strip_prefix("[download] ") {
            // "[download] <path> has already been downloaded"
            let rest = rest
                .strip_suffix(" has already been downloaded")
                .or_else(|| rest.strip_suffix(" has already been downloaded and merged"));
            if let Some(f) = rest {
                let f = f.trim();
                if !f.is_empty() && f != "null" {
                    if let Some(it) = &mut cur_item {
                        it.file = Some(f.to_string());
                        it.already = true;
                    }
                    last_file = Some(f.to_string());
                }
                let _ = tx.send(EngineEvent::Phase {
                    id,
                    text: "Downloading".into(),
                });
            }
        } else if l.starts_with("[MoveFiles]") {
            // "[MoveFiles] Moving file "<tmp>" to "<final>""
            if let Some(dst) = quoted_strings(&l).pop() {
                if let Some(it) = &mut cur_item {
                    it.file = Some(dst.clone());
                }
                last_file = Some(dst);
            }
        } else if l.starts_with("[Merger]") {
            if let Some(f) = first_quoted(&l) {
                if let Some(it) = &mut cur_item {
                    it.file = Some(f.clone());
                }
                last_file = Some(f);
            }
            phase_done = true;
            let _ = tx.send(EngineEvent::Phase {
                id,
                text: "Merging video + audio".into(),
            });
        } else if l.starts_with("[ExtractAudio]") {
            if let Some(rest) = l.strip_prefix("[ExtractAudio] Destination: ") {
                let f = rest.trim().to_string();
                if let Some(it) = &mut cur_item {
                    it.file = Some(f.clone());
                }
                last_file = Some(f);
            }
            phase_done = true;
            let _ = tx.send(EngineEvent::Phase {
                id,
                text: "Extracting audio".into(),
            });
        } else if l.starts_with("[EmbedThumbnail]") {
            phase_done = true;
            let _ = tx.send(EngineEvent::Phase {
                id,
                text: "Embedding thumbnail".into(),
            });
        } else if l.starts_with("[Metadata]") || l.starts_with("[ModifyChapters]") {
            phase_done = true;
            let _ = tx.send(EngineEvent::Phase {
                id,
                text: "Writing metadata".into(),
            });
        } else if l.starts_with("[SponsorBlock]") {
            let _ = tx.send(EngineEvent::Phase {
                id,
                text: "Applying SponsorBlock".into(),
            });
        } else if l.starts_with("[VideoRemuxer]") || l.starts_with("[VideoConvertor]") {
            let _ = tx.send(EngineEvent::Phase {
                id,
                text: "Converting container".into(),
            });
        } else if l.starts_with("[info]") {
            let msg = l.trim_start_matches("[info]").trim();
            if msg.starts_with("Downloading") {
                let _ = tx.send(EngineEvent::Phase {
                    id,
                    text: msg.to_string(),
                });
            }
        }
        let _ = tx.send(EngineEvent::Log { id, line: l });
    }

    let status = child.wait();
    for h in reader_handles {
        let _ = h.join();
    }
    pids.lock().unwrap().remove(&id);
    let was_cancelled = cancelled.lock().unwrap().remove(&id);
    let was_paused = paused.lock().unwrap().remove(&id);

    // An interrupted item is not complete: drop its tracking without reporting.
    if !was_cancelled && !was_paused {
        let _ = flush_item(
            &mut cur_item,
            &tx,
            id,
            &mut items_done,
            &mut items_failed,
            &mut streak,
        );
    }
    drop(cur_item.take());

    // Paused jobs keep their temp dir so yt-dlp can continue on resume.
    if !(was_paused && !was_cancelled) {
        let _ = std::fs::remove_dir_all(&tmp);
    }

    if was_cancelled {
        return Outcome::Cancelled;
    }
    if was_paused {
        return Outcome::Paused;
    }
    if stopped_for_403 {
        let msg = stopped_after_403_message(streak.consecutive_403, items_done, items_failed.len());
        let _ = tx.send(EngineEvent::Log {
            id,
            line: format!("[tubedock] {msg}"),
        });
        return Outcome::Failed(msg);
    }

    if playlist_started {
        if items_done > 0 {
            Outcome::Success { path: last_file }
        } else if !items_failed.is_empty() {
            let first = items_failed
                .first()
                .map(|(_, e)| e.clone())
                .unwrap_or_else(|| "Unknown error".into());
            if items_failed.len() > 1 {
                Outcome::Failed(format!(
                    "None of the {} videos in this playlist could be downloaded. {first}",
                    items_failed.len()
                ))
            } else {
                Outcome::Failed(first)
            }
        } else {
            // Playlist with zero usable entries.
            match status {
                Ok(s) if s.success() => {
                    Outcome::Failed("No downloadable videos were found in this playlist.".into())
                }
                Ok(_) => {
                    let msg = err_lines
                        .last()
                        .cloned()
                        .unwrap_or_else(|| "yt-dlp exited with an error".into());
                    Outcome::Failed(friendly_error(&msg))
                }
                Err(e) => Outcome::Failed(format!("Lost track of yt-dlp: {e}")),
            }
        }
    } else {
        match status {
            Ok(s) if s.success() => Outcome::Success { path: last_file },
            Ok(_) => {
                let msg = err_lines
                    .last()
                    .cloned()
                    .unwrap_or_else(|| "yt-dlp exited with an error".into());
                Outcome::Failed(friendly_error(&msg))
            }
            Err(e) => Outcome::Failed(format!("Lost track of yt-dlp: {e}")),
        }
    }
}

fn parse_progress(rest: &str) -> Option<Progress> {
    let parts: Vec<&str> = rest.split('|').collect();
    if parts.len() < 6 {
        return None;
    }
    let num = |s: &str| -> f64 {
        let t = s.trim();
        if t.is_empty() || t == "NA" || t == "None" || t == "N/A" {
            -1.0
        } else {
            t.parse::<f64>().unwrap_or(-1.0)
        }
    };
    let downloaded = num(parts[1]).max(0.0);
    let total_bytes = num(parts[2]);
    let total_est = num(parts[3]);
    let speed = num(parts[4]);
    let eta = num(parts[5]);

    let total = if total_bytes > 0.0 {
        total_bytes
    } else if total_est > 0.0 {
        total_est
    } else {
        0.0
    };
    let percent = if total > 0.0 {
        ((downloaded / total) as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    Some(Progress {
        percent,
        downloaded,
        total,
        speed,
        eta,
    })
}

/// Strip ANSI colour codes and trim whitespace.
fn clean_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for n in chars.by_ref() {
                    if n.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out.trim().to_string()
}

fn first_quoted(s: &str) -> Option<String> {
    let start = s.find('"')? + 1;
    let rest = &s[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// Turn raw yt-dlp errors into something a human can act on.
pub fn friendly_error(raw: &str) -> String {
    let msg = raw.trim().trim_start_matches("ERROR:").trim();
    let lower = msg.to_lowercase();
    if lower.contains("sign in to confirm") || lower.contains("not a bot") {
        return "YouTube asked to verify you're human. Open Settings → Network and pick a browser under “Cookies from browser”, then try again.".into();
    }
    if lower.contains("page needs to be reloaded")
        || lower.contains("nsig extraction failed")
        || lower.contains("unable to extract")
    {
        return "YouTube couldn't hand out this video right now. Try again in a moment, or set a browser under Settings → Network → “Cookies from browser”.".into();
    }
    if lower.contains("http error 403") || lower.contains("403 forbidden") || lower.contains("forbidden") {
        return "The site refused the request (HTTP 403). A fresh yt-dlp, cookies or a VPN may be needed.".into();
    }
    if lower.contains("timed out") || lower.contains("timeout") {
        return "The request timed out. Check your connection and try again.".into();
    }
    if lower.contains("unsupported url") {
        return "That URL isn't supported. Paste a link to a video or playlist.".into();
    }
    if lower.contains("ffmpeg") && lower.contains("not found") {
        return "ffmpeg was not found. Set its location in Settings → Tools.".into();
    }
    if lower.contains("private video") || lower.contains("members-only") || lower.contains("login required") {
        return format!("This video is private or login-only. {msg}");
    }
    if lower.contains("video unavailable") {
        return "This video is unavailable (removed, region-locked, or private).".into();
    }
    if msg.chars().count() > 280 {
        let cut: String = msg.chars().take(277).collect();
        format!("{cut}…")
    } else {
        msg.to_string()
    }
}

// ───────────────────────────── Dependency checks ─────────────────────────────

fn parse_deno_version(stdout: &str) -> Option<String> {
    // "deno 2.9.10 (stable, release, x86_64-unknown-linux-gnu)"
    let mut parts = stdout.lines().next()?.split_whitespace();
    if parts.next()? != "deno" {
        return None;
    }
    let version = parts.next()?;
    let version = version.trim_start_matches('v');
    let core = version.split(['-', '+']).next()?;
    let mut nums = core.split('.');
    let major: u64 = nums.next()?.parse().ok()?;
    let minor: u64 = nums.next().unwrap_or("0").parse().ok()?;
    let patch: u64 = nums.next().unwrap_or("0").parse().ok()?;
    // yt-dlp's JavaScript challenge solver requires Deno 2.3+.
    if (major, minor, patch) >= (2, 3, 0) {
        Some(format!("Deno {version}"))
    } else {
        None
    }
}

/// Detect a JavaScript runtime that yt-dlp will use with TubeDock's default
/// arguments. Only Deno counts: current yt-dlp enables Deno by default, while
/// Node 22+ would require passing `--js-runtimes node`.
pub fn detect_js_runtime() -> Option<String> {
    let mut cmd = Command::new("deno");
    apply_child_path(&mut cmd);
    let out = cmd
        .arg("--version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_deno_version(&String::from_utf8_lossy(&out.stdout))
}

pub fn spawn_deps(tx: Sender<EngineEvent>, ytdlp: String, ffmpeg: String) {
    thread::spawn(move || {
        let mut deps = Deps::default();

        let mut ytdlp_cmd = Command::new(&ytdlp);
        apply_child_path(&mut ytdlp_cmd);
        if let Ok(out) = ytdlp_cmd
            .arg("--version")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        {
            if out.status.success() {
                let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !v.is_empty() {
                    deps.ytdlp_version = Some(v);
                }
            }
        }

        if let Ok(out) = Command::new(&ffmpeg)
            .arg("-version")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                let first = text.lines().next().unwrap_or("");
                // "ffmpeg version 7.1.5-0+deb13u1 Copyright ..."
                let v = first
                    .split_whitespace()
                    .nth(2)
                    .unwrap_or("")
                    .to_string();
                deps.ffmpeg_version = Some(if v.is_empty() { "installed".into() } else { v });
            }
        }

        deps.js_runtime = detect_js_runtime();

        let _ = tx.send(EngineEvent::Deps(deps));
    });
}

/// Run `yt-dlp -U` (self-update) in the background and report the result as a toast.
pub fn spawn_update(tx: Sender<EngineEvent>, ytdlp: String) {
    thread::spawn(move || {
        let mut cmd = Command::new(&ytdlp);
        apply_child_path(&mut cmd);
        let result = cmd.arg("-U").stdin(Stdio::null()).output();
        let msg = match result {
            Ok(out) => {
                let combined = format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                let line = combined
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("")
                    .trim()
                    .trim_start_matches("ERROR:")
                    .trim()
                    .to_string();
                let lower = combined.to_lowercase();
                if out.status.success() {
                    if line.is_empty() {
                        "yt-dlp is up to date".to_string()
                    } else {
                        line
                    }
                } else if lower.contains("installed via apt") {
                    "This yt-dlp is managed by apt — update it with your package manager".to_string()
                } else if line.is_empty() {
                    "yt-dlp update failed".to_string()
                } else {
                    format!("Update failed: {line}")
                }
            }
            Err(e) => format!("Could not run yt-dlp: {e}"),
        };
        // Reuse Meta-free channel: send as a synthetic log-less event.
        let _ = tx.send(EngineEvent::UpdateDone(msg));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_req() -> DownloadRequest {
        DownloadRequest {
            id: 7,
            url: "https://example.com/watch?v=abc".into(),
            preset: Preset::P1080,
            container: Container::Auto,
            custom_format: String::new(),
            playlist: true,
            subtitles: false,
            auto_subs: false,
            embed_thumb: false,
            embed_meta: false,
            sponsorblock: false,
            out_dir: PathBuf::from("/tmp/tubedock-tests"),
            playlist_dir: None,
            number_playlist: true,
            filename_tpl: "%(title)s [%(id)s].%(ext)s".into(),
            cookie_browser: String::new(),
            rate_limit: String::new(),
            proxy: String::new(),
            extra_args: String::new(),
            ytdlp: "yt-dlp".into(),
            ffmpeg: "ffmpeg".into(),
        }
    }

    fn flag_value(args: &[String], flag: &str) -> Option<String> {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    }

    #[test]
    fn sanitize_component_replaces_reserved_characters() {
        assert_eq!(
            sanitize_component("My/Playlist: Best? <2024> *| \"x\""),
            "My Playlist Best 2024 x"
        );
        assert_eq!(sanitize_component("A\u{0}B\nC\tD"), "A B C D");
        assert_eq!(sanitize_component("Dr. Who: Part 1"), "Dr. Who Part 1");
        assert_eq!(sanitize_component("日本語 プレイリスト"), "日本語 プレイリスト");
    }

    #[test]
    fn sanitize_component_never_escapes_or_is_empty() {
        assert_eq!(sanitize_component(""), "Playlist");
        assert_eq!(sanitize_component("   "), "Playlist");
        assert_eq!(sanitize_component("..."), "Playlist");
        assert_eq!(sanitize_component(".."), "Playlist");
        assert_eq!(sanitize_component("../evil"), "evil");
        assert!(!sanitize_component("a/b\\c").contains('/'));
        assert!(!sanitize_component("a/b\\c").contains('\\'));
    }

    #[test]
    fn sanitize_component_limits_length() {
        let long = "x".repeat(300);
        let out = sanitize_component(&long);
        assert_eq!(out.chars().count(), 120);
        let long_unicode = "é".repeat(200);
        assert_eq!(sanitize_component(&long_unicode).chars().count(), 120);
    }

    #[test]
    fn numbered_playlist_uses_one_folder_and_original_index() {
        let mut r = base_req();
        r.playlist_dir = Some("Python: Course".into());
        r.number_playlist = true;
        let args = r.args();
        assert!(args.contains(&"--ignore-errors".to_string()));
        assert!(args.contains(&"--yes-playlist".to_string()));
        assert_eq!(
            flag_value(&args, "-o").as_deref(),
            Some("%(playlist_index)03d - %(title)s.%(ext)s")
        );
        assert_eq!(
            flag_value(&args, "-P").as_deref(),
            Some("home:/tmp/tubedock-tests/Python Course")
        );
        assert_eq!(r.base_out_dir(), PathBuf::from("/tmp/tubedock-tests/Python Course"));
    }

    #[test]
    fn unnumbered_playlist_keeps_user_template_inside_folder() {
        let mut r = base_req();
        r.playlist_dir = Some("Course".into());
        r.number_playlist = false;
        let args = r.args();
        assert!(args.contains(&"--ignore-errors".to_string()));
        assert_eq!(
            flag_value(&args, "-o").as_deref(),
            Some("%(title)s [%(id)s].%(ext)s")
        );
        assert_eq!(
            flag_value(&args, "-P").as_deref(),
            Some("home:/tmp/tubedock-tests/Course")
        );
    }

    #[test]
    fn single_video_args_are_unchanged() {
        let mut r = base_req();
        r.playlist_dir = None;
        r.number_playlist = true;
        let args = r.args();
        assert!(!args.contains(&"--ignore-errors".to_string()));
        assert_eq!(
            flag_value(&args, "-o").as_deref(),
            Some("%(title)s [%(id)s].%(ext)s")
        );
        assert_eq!(
            flag_value(&args, "-P").as_deref(),
            Some("home:/tmp/tubedock-tests")
        );
        assert_eq!(r.base_out_dir(), PathBuf::from("/tmp/tubedock-tests"));

        r.playlist = false;
        let args = r.args();
        assert!(args.contains(&"--no-playlist".to_string()));
    }

    #[test]
    fn parses_downloading_item_lines() {
        assert_eq!(
            parse_item_line("[download] Downloading item 3 of 12"),
            Some((3, 12))
        );
        assert_eq!(
            parse_item_line("[download] Downloading item 1 of 1"),
            Some((1, 1))
        );
        assert_eq!(parse_item_line("[download] Downloading item x of 3"), None);
        assert_eq!(parse_item_line("[download] Downloading item 4 of 3"), None);
        assert_eq!(parse_item_line("[download] Destination: foo.mp4"), None);
    }

    #[test]
    fn skipped_lines_cover_private_and_unavailable_videos() {
        assert!(is_skipped_line("ERROR: [youtube] abc: Private video. Sign in"));
        assert!(is_skipped_line("ERROR: [youtube] abc: Video unavailable"));
        assert!(is_skipped_line("WARNING: [youtube] Skipping unavailable video"));
        assert!(!is_skipped_line(
            "ERROR: unable to download video data: HTTP Error 404"
        ));
        assert!(!is_skipped_line("[download] Destination: 001 - Intro.mp4"));
    }

    fn unique_test_id() -> JobId {
        static NEXT: AtomicUsize = AtomicUsize::new(900_000);
        NEXT.fetch_add(1, Ordering::SeqCst) as JobId
    }

    #[cfg(unix)]
    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tubedock-test-{}-{}-{name}",
            std::process::id(),
            unique_test_id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    fn write_script(dir: &std::path::Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        let mut perms = std::fs::metadata(&path).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).unwrap();
        path
    }

    #[cfg(unix)]
    fn wait_event(engine: &Engine, mut pred: impl FnMut(&EngineEvent) -> bool) -> EngineEvent {
        let deadline = std::time::Instant::now() + Duration::from_secs(8);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let ev = engine
                .events
                .recv_timeout(left)
                .expect("timed out waiting for an engine event");
            if pred(&ev) {
                return ev;
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn pause_before_pid_insert_stops_worker_and_keeps_temp_dir() {
        let dir = test_dir("pause-race");
        let script = write_script(&dir, "yt-dlp", "sleep 30");
        let id = unique_test_id();
        let mut req = base_req();
        req.id = id;
        req.ytdlp = script.to_string_lossy().to_string();
        req.out_dir = dir.clone();
        let tmp = req.temp_dir();
        let _ = std::fs::remove_dir_all(&tmp);

        let pids: PidMap = Arc::new(Mutex::new(HashMap::new()));
        let cancelled: FlagSet = Arc::new(Mutex::new(HashSet::new()));
        let paused: FlagSet = Arc::new(Mutex::new(HashSet::new()));
        paused.lock().unwrap().insert(id);
        let (tx, _rx) = channel::<EngineEvent>();

        let outcome = run_download(req, tx, pids.clone(), cancelled, paused.clone(), false);
        assert!(matches!(outcome, Outcome::Paused), "expected Paused, got {outcome:?}");
        assert!(tmp.is_dir(), "paused job must keep its temp dir");
        assert!(!paused.lock().unwrap().contains(&id));
        assert!(pids.lock().unwrap().is_empty());

        let _ = std::fs::remove_dir_all(&tmp);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn child_path_includes_user_bin_directories_and_keeps_existing() {
        let home = Path::new("/home/alice");
        let existing = OsStr::new("/usr/bin:/home/alice/.local/bin:/bin");
        let path = build_child_path(Some(existing), home);
        let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
        assert_eq!(
            dirs,
            vec![
                PathBuf::from("/home/alice/.local/bin"),
                PathBuf::from("/home/alice/.deno/bin"),
                PathBuf::from("/home/alice/.cargo/bin"),
                PathBuf::from("/home/alice/bin"),
                PathBuf::from("/usr/bin"),
                PathBuf::from("/bin"),
            ]
        );
        assert_eq!(dirs.iter().filter(|d| d.ends_with(".local/bin")).count(), 1);
    }

    #[test]
    fn detects_http_403_errors() {
        assert!(is_403_error(
            "ERROR: unable to download video data: HTTP Error 403: Forbidden"
        ));
        assert!(is_403_error("ERROR: HTTP Error 403"));
        assert!(!is_403_error(
            "ERROR: unable to download video data: HTTP Error 404"
        ));
        assert!(!is_403_error(
            "ERROR: [youtube] abc: Private video. Sign in"
        ));
    }

    #[test]
    fn failure_streak_stops_after_five_consecutive_403s() {
        let err403 = "ERROR: unable to download video data: HTTP Error 403: Forbidden";
        let mut streak = FailureStreak::default();
        for _ in 0..4 {
            assert!(!streak.record(Some(err403)));
        }
        assert_eq!(streak.consecutive_403, 4);

        // A successful item breaks the streak.
        assert!(!streak.record(None));
        assert_eq!(streak.consecutive_403, 0);

        // A different error also breaks the streak.
        for _ in 0..4 {
            assert!(!streak.record(Some(err403)));
        }
        assert!(!streak.record(Some("ERROR: unable to download video data: HTTP Error 404")));
        assert_eq!(streak.consecutive_403, 0);

        for i in 1..=MAX_CONSECUTIVE_403 {
            let stop = streak.record(Some(err403));
            assert_eq!(stop, i == MAX_CONSECUTIVE_403);
        }
        assert_eq!(streak.consecutive_403, MAX_CONSECUTIVE_403);
    }

    #[test]
    fn stopped_message_is_clear_and_actionable() {
        let msg = stopped_after_403_message(5, 2, 5);
        assert!(msg.contains("5 consecutive HTTP 403 errors"));
        assert!(msg.contains("2 saved"));
        assert!(msg.contains("5 failed"));
        assert!(msg.contains("Deno 2.3+"));
        assert!(msg.contains("cookies"));
    }

    #[test]
    fn parses_supported_deno_versions() {
        assert_eq!(
            parse_deno_version("deno 2.9.10 (stable, release, x86_64-unknown-linux-gnu)\n"),
            Some("Deno 2.9.10".into())
        );
        assert_eq!(
            parse_deno_version("deno 2.3.0\n"),
            Some("Deno 2.3.0".into())
        );
        assert_eq!(
            parse_deno_version("deno 2.10.0-rc.1\n"),
            Some("Deno 2.10.0-rc.1".into())
        );
        assert_eq!(parse_deno_version("deno 2.2.15\n"), None);
        assert_eq!(parse_deno_version("deno 1.46.3\n"), None);
        assert_eq!(parse_deno_version("node v22.0.0\n"), None);
        assert_eq!(parse_deno_version(""), None);
    }

    #[test]
    fn playlist_args_do_not_force_overwrites() {
        let mut r = base_req();
        r.playlist_dir = Some("Course".into());
        let args = r.args();
        assert!(!args.iter().any(|a| a.contains("force-overwrites")));
    }

    #[cfg(unix)]
    #[test]
    fn playlist_success_resets_the_403_streak() {
        use std::os::unix::fs::PermissionsExt;

        let id = 810_000 + u64::from(std::process::id() % 100_000);
        let script_dir = std::env::temp_dir().join(format!("tubedock-fake-ytdlp-ok-{id}"));
        std::fs::create_dir_all(&script_dir).unwrap();
        let script = script_dir.join("yt-dlp-fake");
        let body = r#"#!/bin/sh
i=1
while [ "$i" -le 4 ]; do
  echo "[download] Downloading item $i of 9"
  echo "ERROR: unable to download video data: HTTP Error 403: Forbidden"
  i=$((i + 1))
done
echo "[download] Downloading item 5 of 9"
echo "[download] Destination: /tmp/tubedock-tests/Course/005 - Ok.mp4"
i=6
while [ "$i" -le 9 ]; do
  echo "[download] Downloading item $i of 9"
  echo "ERROR: unable to download video data: HTTP Error 403: Forbidden"
  i=$((i + 1))
done
echo "[download] Finished downloading playlist: Fake"
"#;
        std::fs::write(&script, body).unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();

        let mut req = base_req();
        req.id = id;
        req.playlist_dir = Some("Fake Playlist".into());
        req.ytdlp = script.to_string_lossy().to_string();

        let (tx, rx) = channel();
        let pids: PidMap = Arc::new(Mutex::new(HashMap::new()));
        let cancelled: FlagSet = Arc::new(Mutex::new(HashSet::new()));
        let paused: FlagSet = Arc::new(Mutex::new(HashSet::new()));
        let outcome = run_download(req, tx, pids, cancelled, paused, false);

        let mut started = 0usize;
        let mut done = 0usize;
        let mut failed = 0usize;
        while let Ok(ev) = rx.try_recv() {
            match ev {
                EngineEvent::ItemStarted { .. } => started += 1,
                EngineEvent::ItemDone { .. } => done += 1,
                EngineEvent::ItemFailed { .. } => failed += 1,
                _ => {}
            }
        }
        let _ = std::fs::remove_dir_all(&script_dir);

        assert_eq!(started, 9);
        assert_eq!(done, 1);
        assert_eq!(failed, 8);
        assert!(matches!(outcome, Outcome::Success { .. }));
    }

    #[cfg(unix)]
    #[test]
    fn cancel_before_pid_insert_stops_worker_and_removes_temp_dir() {
        let dir = test_dir("cancel-race");
        let script = write_script(&dir, "yt-dlp", "sleep 30");
        let id = unique_test_id();
        let mut req = base_req();
        req.id = id;
        req.ytdlp = script.to_string_lossy().to_string();
        req.out_dir = dir.clone();
        let tmp = req.temp_dir();
        let _ = std::fs::remove_dir_all(&tmp);

        let pids: PidMap = Arc::new(Mutex::new(HashMap::new()));
        let cancelled: FlagSet = Arc::new(Mutex::new(HashSet::new()));
        let paused: FlagSet = Arc::new(Mutex::new(HashSet::new()));
        cancelled.lock().unwrap().insert(id);
        let (tx, _rx) = channel::<EngineEvent>();

        let outcome = run_download(req, tx, pids.clone(), cancelled.clone(), paused, false);
        assert!(matches!(outcome, Outcome::Cancelled), "expected Cancelled, got {outcome:?}");
        assert!(!tmp.exists(), "cancelled job must remove its temp dir");
        assert!(!cancelled.lock().unwrap().contains(&id));
        assert!(pids.lock().unwrap().is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn resume_keeps_temp_files_while_fresh_run_wipes_them() {
        let dir = test_dir("resume-temp");
        let id = unique_test_id();
        let mut req = base_req();
        req.id = id;
        req.out_dir = dir.clone();
        let tmp = req.temp_dir();
        let marker = tmp.join("resume.marker");
        let result = dir.join("result.txt");
        let script = write_script(
            &dir,
            "yt-dlp",
            &format!(
                "if [ -f '{}' ]; then echo kept > '{}'; else echo wiped > '{}'; fi\nexit 0",
                marker.to_string_lossy(),
                result.to_string_lossy(),
                result.to_string_lossy()
            ),
        );
        req.ytdlp = script.to_string_lossy().to_string();

        let make_sets = || {
            (
                Arc::new(Mutex::new(HashMap::new())),
                Arc::new(Mutex::new(HashSet::new())),
                Arc::new(Mutex::new(HashSet::new())),
            )
        };

        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(&marker, "keep").unwrap();
        let (pids, cancelled, paused) = make_sets();
        let (tx, _rx) = channel::<EngineEvent>();
        let outcome = run_download(req.clone(), tx, pids, cancelled, paused, true);
        assert!(matches!(outcome, Outcome::Success { .. }), "expected Success, got {outcome:?}");
        assert_eq!(std::fs::read_to_string(&result).unwrap().trim(), "kept");
        assert!(!tmp.exists(), "finished resumed job must clean up its temp dir");

        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(&marker, "wipe").unwrap();
        let (pids, cancelled, paused) = make_sets();
        let (tx, _rx) = channel::<EngineEvent>();
        let outcome = run_download(req, tx, pids, cancelled, paused, false);
        assert!(matches!(outcome, Outcome::Success { .. }), "expected Success, got {outcome:?}");
        assert_eq!(std::fs::read_to_string(&result).unwrap().trim(), "wiped");
        assert!(!tmp.exists());

        let _ = std::fs::remove_dir_all(&tmp);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn pausing_a_queued_job_removes_it_from_pending() {
        let dir = test_dir("queued-pause");
        let log = dir.join("invocations.log");
        let script = write_script(
            &dir,
            "yt-dlp",
            &format!("echo \"$@\" >> '{}'\nsleep 30", log.to_string_lossy()),
        );
        let id1 = unique_test_id();
        let id2 = unique_test_id();
        let mut req1 = base_req();
        req1.id = id1;
        req1.url = "https://example.com/first".into();
        req1.ytdlp = script.to_string_lossy().to_string();
        req1.out_dir = dir.clone();
        let mut req2 = base_req();
        req2.id = id2;
        req2.url = "https://example.com/second".into();
        req2.ytdlp = script.to_string_lossy().to_string();
        req2.out_dir = dir.clone();
        let queued_tmp = req2.temp_dir();
        let _ = std::fs::remove_dir_all(&queued_tmp);
        std::fs::create_dir_all(&queued_tmp).unwrap();
        std::fs::write(queued_tmp.join("marker"), "keep").unwrap();

        let req1_tmp = req1.temp_dir();
        let engine = Engine::new(1);
        engine.enqueue(req1);
        wait_event(&engine, |ev| matches!(ev, EngineEvent::Started(ev_id) if *ev_id == id1));
        engine.enqueue(req2);
        engine.pause(id2);

        let finished = wait_event(
            &engine,
            |ev| matches!(ev, EngineEvent::Finished { id, .. } if *id == id2),
        );
        match finished {
            EngineEvent::Finished { id, outcome } => {
                assert_eq!(id, id2);
                assert!(matches!(outcome, Outcome::Paused), "expected Paused, got {outcome:?}");
            }
            _ => unreachable!(),
        }
        assert!(
            !std::fs::read_to_string(&log).unwrap_or_default().contains("second"),
            "queued paused job must never be started"
        );
        assert!(queued_tmp.join("marker").exists(), "queued pause must keep temp files");

        engine.cancel(id1);
        let finished = wait_event(
            &engine,
            |ev| matches!(ev, EngineEvent::Finished { id, .. } if *id == id1),
        );
        match finished {
            EngineEvent::Finished { outcome, .. } => {
                assert!(matches!(outcome, Outcome::Cancelled), "expected Cancelled, got {outcome:?}");
            }
            _ => unreachable!(),
        }

        let _ = std::fs::remove_dir_all(&queued_tmp);
        let _ = std::fs::remove_dir_all(&req1_tmp);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn engine_pause_then_resume_continues_with_saved_temp_files() {
        let dir = test_dir("engine-resume");
        let id = unique_test_id();
        let mut req = base_req();
        req.id = id;
        req.out_dir = dir.clone();
        let tmp = req.temp_dir();
        let marker = tmp.join("kept.marker");
        let count = dir.join("count");
        let result = dir.join("result.txt");
        let script = write_script(
            &dir,
            "yt-dlp",
            &format!(
                "COUNT='{}'\n\
                 mkdir -p '{}'\n\
                 if [ -f \"$COUNT\" ]; then n=$(cat \"$COUNT\"); else n=0; fi\n\
                 n=$((n + 1)); echo \"$n\" > \"$COUNT\"\n\
                 if [ \"$n\" -eq 1 ]; then\n\
                   echo first > '{}'\n\
                   echo '##TD_PROG##downloading|1|10|10|1|1'\n\
                   sleep 30\n\
                 else\n\
                   if [ -f '{}' ]; then echo kept > '{}'; else echo wiped > '{}'; fi\n\
                   exit 0\n\
                 fi",
                count.to_string_lossy(),
                tmp.to_string_lossy(),
                marker.to_string_lossy(),
                marker.to_string_lossy(),
                result.to_string_lossy(),
                result.to_string_lossy()
            ),
        );
        req.ytdlp = script.to_string_lossy().to_string();
        let _ = std::fs::remove_dir_all(&tmp);

        let engine = Engine::new(1);
        engine.enqueue(req.clone());
        wait_event(&engine, |ev| matches!(ev, EngineEvent::Started(ev_id) if *ev_id == id));

        let deadline = std::time::Instant::now() + Duration::from_secs(8);
        while !marker.exists() {
            assert!(std::time::Instant::now() < deadline, "fake yt-dlp did not start");
            thread::sleep(Duration::from_millis(20));
        }
        engine.pause(id);
        let finished = wait_event(
            &engine,
            |ev| matches!(ev, EngineEvent::Finished { id: ev_id, .. } if *ev_id == id),
        );
        match finished {
            EngineEvent::Finished { outcome, .. } => {
                assert!(matches!(outcome, Outcome::Paused), "expected Paused, got {outcome:?}");
            }
            _ => unreachable!(),
        }
        assert!(marker.exists(), "paused job must keep partial temp files");

        engine.resume(req);
        let finished = wait_event(
            &engine,
            |ev| matches!(ev, EngineEvent::Finished { id: ev_id, .. } if *ev_id == id),
        );
        match finished {
            EngineEvent::Finished { outcome, .. } => {
                assert!(matches!(outcome, Outcome::Success { .. }), "expected Success, got {outcome:?}");
            }
            _ => unreachable!(),
        }
        assert_eq!(std::fs::read_to_string(&result).unwrap().trim(), "kept");
        assert!(!tmp.exists(), "finished resumed job must clean up its temp dir");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn playlist_stops_after_five_consecutive_403_items() {
        use std::os::unix::fs::PermissionsExt;

        let id = 800_000 + u64::from(std::process::id() % 100_000);
        let script_dir = std::env::temp_dir().join(format!("tubedock-fake-ytdlp-{id}"));
        std::fs::create_dir_all(&script_dir).unwrap();
        let script = script_dir.join("yt-dlp-fake");
        let body = r#"#!/bin/sh
i=1
while [ "$i" -le 10 ]; do
  echo "[download] Downloading item $i of 10"
  echo "ERROR: unable to download video data: HTTP Error 403: Forbidden"
  i=$((i + 1))
done
echo "[download] Finished downloading playlist: Fake"
"#;
        std::fs::write(&script, body).unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();

        let mut req = base_req();
        req.id = id;
        req.playlist_dir = Some("Fake Playlist".into());
        req.ytdlp = script.to_string_lossy().to_string();

        let (tx, rx) = channel();
        let pids: PidMap = Arc::new(Mutex::new(HashMap::new()));
        let cancelled: FlagSet = Arc::new(Mutex::new(HashSet::new()));
        let paused: FlagSet = Arc::new(Mutex::new(HashSet::new()));
        let outcome = run_download(req, tx, pids, cancelled, paused, false);

        let mut started = 0usize;
        let mut failed = 0usize;
        while let Ok(ev) = rx.try_recv() {
            match ev {
                EngineEvent::ItemStarted { .. } => started += 1,
                EngineEvent::ItemFailed { .. } => failed += 1,
                _ => {}
            }
        }
        let _ = std::fs::remove_dir_all(&script_dir);

        assert_eq!(started, MAX_CONSECUTIVE_403);
        assert_eq!(failed, MAX_CONSECUTIVE_403);
        match outcome {
            Outcome::Failed(msg) => {
                assert!(msg.contains("5 consecutive HTTP 403 errors"), "{msg}");
                assert!(msg.contains("0 saved, 5 failed"), "{msg}");
            }
            other => panic!("expected early-stop failure, got {other:?}"),
        }
    }
}
