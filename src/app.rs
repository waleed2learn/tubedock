use crate::config::Config;
use crate::engine::{
    self, Container, Deps, DownloadRequest, Engine, EngineEvent, JobId, Outcome, Preset,
    sanitize_component,
};
use crate::media::{self, MediaInfo};
use crate::picker::{FolderPicker, PickerTarget};
use crate::text;
use crate::theme::{self, Palette};
use crate::widgets::{self, BtnKind, Icon};
use eframe::CreationContext;
use egui::{
    Align, Context, Frame, Id, Layout, Margin, RichText, ScrollArea, Sense, Stroke, Ui, Vec2,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    All,
    Active,
    Done,
    Failed,
}

#[derive(Clone, PartialEq, Debug)]
pub enum JobState {
    Queued,
    Running,
    Post(String),
    Paused,
    Done,
    Failed(String),
    Cancelled,
}

#[derive(Clone, PartialEq, Debug)]
pub enum ItemStatus {
    Pending,
    Running,
    Done { already: bool },
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct PlaylistItemState {
    /// 1-based position in the original playlist.
    pub index: usize,
    pub title: String,
    pub status: ItemStatus,
}

/// Playlist state attached to a job when a playlist is being downloaded.
#[derive(Clone, Debug)]
pub struct PlaylistJob {
    /// Sanitized folder name (relative to the download directory).
    pub folder: String,
    pub folder_path: PathBuf,
    pub total: usize,
    /// Original playlist index of the video currently downloading.
    pub current: Option<usize>,
    pub current_frac: f32,
    pub items: Vec<PlaylistItemState>,
}

impl PlaylistJob {
    pub fn done(&self) -> usize {
        self.items
            .iter()
            .filter(|i| matches!(i.status, ItemStatus::Done { .. }))
            .count()
    }

    pub fn failed(&self) -> usize {
        self.items
            .iter()
            .filter(|i| matches!(i.status, ItemStatus::Failed(_)))
            .count()
    }

    pub fn item(&self, index: usize) -> Option<&PlaylistItemState> {
        self.items
            .iter()
            .find(|i| i.index == index)
            .or_else(|| index.checked_sub(1).and_then(|p| self.items.get(p)))
    }

    pub fn item_mut(&mut self, index: usize) -> Option<&mut PlaylistItemState> {
        if let Some(pos) = self.items.iter().position(|i| i.index == index) {
            return self.items.get_mut(pos);
        }
        index.checked_sub(1).and_then(|p| self.items.get_mut(p))
    }

    pub fn current_title(&self) -> Option<&str> {
        self.current.and_then(|i| self.item(i)).map(|i| i.title.as_str())
    }

    /// Make sure the item list covers `total` entries (yt-dlp may know about
    /// more entries than the metadata snapshot did).
    pub fn ensure_total(&mut self, total: usize) {
        if total > self.total {
            self.total = total;
        }
        if self.items.is_empty() {
            for i in 1..=self.total {
                self.items.push(PlaylistItemState {
                    index: i,
                    title: format!("Video {i}"),
                    status: ItemStatus::Pending,
                });
            }
        }
    }

    /// Anything still pending when the playlist finishes never downloaded.
    pub fn finalize_pending_as_failed(&mut self) {
        for it in &mut self.items {
            if matches!(it.status, ItemStatus::Pending | ItemStatus::Running) {
                let why = if it.title.to_lowercase().contains("private") {
                    "Private video"
                } else {
                    "Not downloaded — skipped"
                };
                it.status = ItemStatus::Failed(why.into());
            }
        }
        self.current = None;
        self.current_frac = 0.0;
    }

    pub fn reset_pending(&mut self) {
        for it in &mut self.items {
            if !matches!(it.status, ItemStatus::Pending) {
                it.status = ItemStatus::Pending;
            }
        }
        self.current = None;
        self.current_frac = 0.0;
    }

    /// Keep saved/failed items as they are and put an interrupted item back
    /// to pending, ready for resume.
    pub fn suspend_current(&mut self) {
        for it in &mut self.items {
            if matches!(it.status, ItemStatus::Running) {
                it.status = ItemStatus::Pending;
            }
        }
        self.current = None;
        self.current_frac = 0.0;
    }
}

pub struct Job {
    pub id: JobId,
    pub title: String,
    pub url: String,
    pub channel: Option<String>,
    pub preset: Preset,
    pub container: Container,
    /// Original request used for this job; resume reuses it unchanged.
    pub request: DownloadRequest,
    pub state: JobState,
    pub pausing: bool,
    pub cancel_requested: bool,
    pub progress: f32,
    pub speed: f64,
    pub eta: f64,
    pub downloaded: f64,
    pub total: f64,
    pub log: Vec<String>,
    pub show_log: bool,
    pub file: Option<String>,
    pub thumb: Option<egui::TextureHandle>,
    pub finished: Option<f64>,
    pub playlist: Option<PlaylistJob>,
    pub show_items: bool,
}

impl Job {
    pub fn is_active(&self) -> bool {
        matches!(
            self.state,
            JobState::Queued | JobState::Running | JobState::Post(_) | JobState::Paused
        )
    }

    pub fn matches(&self, f: Filter) -> bool {
        match f {
            Filter::All => true,
            Filter::Active => self.is_active(),
            Filter::Done => self.state == JobState::Done,
            Filter::Failed => matches!(self.state, JobState::Failed(_) | JobState::Cancelled),
        }
    }

    pub fn summary(&self) -> String {
        self.preset.summary(self.container)
    }
}

pub enum Analysis {
    Idle,
    Loading { req: u64, url: String },
    Ready { url: String, info: MediaInfo },
    Error { url: String, msg: String },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Ok,
    Err,
}

pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub born: f64,
}

pub enum ThumbTarget {
    Preview,
    Job(JobId),
}

pub struct TubeDock {
    pub cfg: Config,
    pub pal: Palette,
    pub engine: Engine,
    pub deps: Deps,

    pub url_input: String,
    pub analysis: Analysis,
    pub preview_thumb: Option<egui::TextureHandle>,
    pub url_focused: bool,
    pub(crate) awaiting_paste: bool,
    /// Set when Download is pressed before the link has been analyzed.
    pub pending_download: bool,
    _stay_awake: bool,

    pub jobs: Vec<Job>,
    next_job_id: JobId,
    pub next_req: u64,
    thumb_targets: HashMap<u64, ThumbTarget>,
    pub filter: Filter,

    pub picker: FolderPicker,
    pub show_settings: bool,
    pub settings_draft: Config,
    pub show_advanced: bool,
    pub update_running: bool,

    pub toasts: Vec<Toast>,
    pub time: f64,
    last_frame: Instant,
}

impl TubeDock {
    pub fn new(cc: &CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        theme::install_fonts(ctx);
        let cfg = Config::load();
        let pal = Palette::from_index(cfg.accent);
        theme::apply(ctx, &pal);
        ctx.data_mut(|d| d.insert_temp(Id::new("td-palette"), pal));

        let engine = Engine::new(cfg.concurrency);
        engine::spawn_deps(
            engine.evt_tx.clone(),
            Self::bin(&cfg.ytdlp_path, "yt-dlp"),
            Self::bin(&cfg.ffmpeg_path, "ffmpeg"),
        );

        Self {
            settings_draft: cfg.clone(),
            cfg,
            pal,
            engine,
            deps: Deps::default(),
            url_input: String::new(),
            analysis: Analysis::Idle,
            preview_thumb: None,
            url_focused: false,
            awaiting_paste: false,
            pending_download: false,
            _stay_awake: false,
            jobs: Vec::new(),
            next_job_id: 1,
            next_req: 1,
            thumb_targets: HashMap::new(),
            filter: Filter::All,
            picker: FolderPicker::default(),
            show_settings: false,
            show_advanced: false,
            update_running: false,
            toasts: Vec::new(),
            time: 0.0,
            last_frame: Instant::now(),
        }
    }

    /// Resolve a configured tool path. Bare command names are searched in
    /// `PATH` plus the usual per-user bin folders, so the app finds tools even
    /// when launched from a desktop launcher with a minimal environment.
    pub(crate) fn bin(path: &str, default: &str) -> String {
        let p = path.trim();
        let p = if p.is_empty() { default } else { p };
        if p.contains('/') {
            return p.to_string();
        }
        let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|v| std::env::split_paths(&v).collect())
            .unwrap_or_default();
        if let Some(home) = dirs::home_dir() {
            for extra in [".local/bin", ".cargo/bin", "bin"] {
                let d = home.join(extra);
                if !dirs.iter().any(|x| *x == d) {
                    dirs.push(d);
                }
            }
        }
        for d in dirs {
            let cand = d.join(p);
            if cand.is_file() {
                return cand.to_string_lossy().to_string();
            }
        }
        // System directories as a last resort.
        for base in ["/usr/local/bin", "/usr/bin", "/bin"] {
            let cand = Path::new(base).join(p);
            if cand.is_file() {
                return cand.to_string_lossy().to_string();
            }
        }
        p.to_string()
    }

    pub fn ytdlp_bin(&self) -> String {
        Self::bin(&self.cfg.ytdlp_path, "yt-dlp")
    }

    pub fn make_request(&self, id: JobId, url: &str, playlist_dir: Option<String>) -> DownloadRequest {
        let c = &self.cfg;
        let dir = c.download_dir.trim();
        DownloadRequest {
            id,
            url: url.to_string(),
            preset: c.preset,
            container: c.container,
            custom_format: c.custom_format.clone(),
            playlist: c.playlist,
            subtitles: c.subtitles,
            auto_subs: c.auto_subs,
            embed_thumb: c.embed_thumb,
            embed_meta: c.embed_meta,
            sponsorblock: c.sponsorblock,
            out_dir: PathBuf::from(if dir.is_empty() { "." } else { dir }),
            playlist_dir,
            number_playlist: c.number_playlist,
            filename_tpl: c.filename_template.clone(),
            cookie_browser: c.cookie_browser.clone(),
            rate_limit: c.rate_limit.clone(),
            proxy: c.proxy.clone(),
            extra_args: c.extra_args.clone(),
            ytdlp: self.ytdlp_bin(),
            ffmpeg: c.ffmpeg_path.clone(),
        }
    }

    pub fn job_mut(&mut self, id: JobId) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|j| j.id == id)
    }

    pub fn toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.toasts.push(Toast {
            text: text.into(),
            kind,
            born: self.time,
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    /// Jobs actively downloading/queued/processing (paused jobs do not count).
    pub fn active_count(&self) -> usize {
        self.jobs
            .iter()
            .filter(|j| matches!(j.state, JobState::Queued | JobState::Running | JobState::Post(_)))
            .count()
    }

    pub fn total_speed(&self) -> f64 {
        self.jobs
            .iter()
            .filter(|j| matches!(j.state, JobState::Running))
            .map(|j| j.speed.max(0.0))
            .sum()
    }

    // ───────────────────────── Actions ─────────────────────────

    pub fn start_analysis(&mut self, ctx: &Context) {
        let Some(url) = extract_urls(&self.url_input).into_iter().next() else {
            self.toast("Paste a video or playlist link first", ToastKind::Info);
            return;
        };
        let req = self.next_req;
        self.next_req += 1;
        self.preview_thumb = None;
        self.analysis = Analysis::Loading {
            req,
            url: url.clone(),
        };
        media::spawn_meta(self.engine.evt_tx.clone(), req, self.ytdlp_bin(), url, self.cfg.playlist);
        ctx.request_repaint();
    }

    pub fn start_download(&mut self, ctx: &Context) {
        let urls = extract_urls(&self.url_input);
        if urls.is_empty() {
            self.toast("Paste a video or playlist link first", ToastKind::Info);
            return;
        }

        // For a single link, make sure we know what it is first: yt-dlp's
        // metadata tells us whether it is a playlist (and its title, for the
        // dedicated folder) or a single video.
        if urls.len() == 1 {
            let url = &urls[0];
            match &self.analysis {
                Analysis::Ready { url: au, .. } if au == url => {}
                // Let yt-dlp report the real problem if metadata failed.
                Analysis::Error { .. } => {}
                Analysis::Loading { url: au, .. } if au == url => {
                    self.pending_download = true;
                    self.toast("Reading link details…", ToastKind::Info);
                    ctx.request_repaint();
                    return;
                }
                _ => {
                    self.pending_download = true;
                    self.start_analysis(ctx);
                    return;
                }
            }
        }
        self.pending_download = false;

        // Make sure the destination exists.
        let dir = self.cfg.download_dir.trim().to_string();
        if !dir.is_empty() && !Path::new(&dir).exists() {
            if let Err(e) = std::fs::create_dir_all(&dir) {
                self.toast(format!("Can't create download folder: {e}"), ToastKind::Err);
                return;
            }
        }

        let mut added = 0usize;
        let mut playlist_added: Option<usize> = None;
        for url in urls {
            let id = self.next_job_id;
            self.next_job_id += 1;

            let info = match &self.analysis {
                Analysis::Ready { url: u, info } if *u == url => Some(info.clone()),
                _ => None,
            };
            let title = info
                .as_ref()
                .map(|i| i.title.clone())
                .unwrap_or_else(|| pretty_url_title(&url));
            let channel = info.as_ref().and_then(|i| i.uploader.clone());
            let thumb_url = info.as_ref().and_then(|i| i.thumbnail.clone());

            let is_playlist = info.as_ref().map(|i| i.is_playlist()).unwrap_or(false)
                && self.cfg.playlist;
            let playlist = if is_playlist {
                let inf = info.as_ref().unwrap();
                let folder = sanitize_component(&inf.title);
                let base = if dir.is_empty() {
                    PathBuf::from(".")
                } else {
                    PathBuf::from(&dir)
                };
                let folder_path = base.join(&folder);
                let mut items: Vec<PlaylistItemState> = inf
                    .playlist_items
                    .iter()
                    .map(|e| PlaylistItemState {
                        index: e.index,
                        title: e.title.clone(),
                        status: ItemStatus::Pending,
                    })
                    .collect();
                let mut total = inf.entries.unwrap_or(items.len()).max(items.len());
                if items.is_empty() {
                    if total == 0 {
                        total = 1;
                    }
                    for i in 1..=total {
                        items.push(PlaylistItemState {
                            index: i,
                            title: format!("Video {i}"),
                            status: ItemStatus::Pending,
                        });
                    }
                }
                playlist_added = Some(total);
                Some(PlaylistJob {
                    folder,
                    folder_path,
                    total,
                    current: None,
                    current_frac: 0.0,
                    items,
                })
            } else {
                None
            };

            let playlist_dir = playlist.as_ref().map(|p| p.folder.clone());
            let request = self.make_request(id, &url, playlist_dir);
            let mut job = Job {
                id,
                title,
                url: url.clone(),
                channel,
                preset: self.cfg.preset,
                container: self.cfg.container,
                request: request.clone(),
                state: JobState::Queued,
                pausing: false,
                cancel_requested: false,
                progress: 0.0,
                speed: 0.0,
                eta: 0.0,
                downloaded: 0.0,
                total: 0.0,
                log: Vec::new(),
                show_log: false,
                file: None,
                thumb: None,
                finished: None,
                playlist,
                show_items: false,
            };

            // Carry the preview thumbnail over without re-fetching it.
            if let Some(tu) = thumb_url {
                if let Analysis::Ready { url: u, .. } = &self.analysis {
                    if *u == url {
                        job.thumb = self.preview_thumb.clone();
                    }
                }
                if job.thumb.is_none() {
                    let treq = self.next_req;
                    self.next_req += 1;
                    self.thumb_targets.insert(treq, ThumbTarget::Job(id));
                    media::spawn_thumb(self.engine.evt_tx.clone(), treq, tu);
                }
            }

            self.jobs.push(job);
            self.engine.enqueue(request);
            added += 1;
        }

        self.url_input.clear();
        self.analysis = Analysis::Idle;
        self.preview_thumb = None;
        self.filter = Filter::All;
        let msg = if let Some(n) = playlist_added {
            format!("Added playlist · {n} videos to the queue")
        } else if added == 1 {
            "Added to the queue".to_string()
        } else {
            format!("Added {added} links to the queue")
        };
        self.toast(msg, ToastKind::Ok);
        ctx.request_repaint();
    }

    pub fn cancel_job(&mut self, id: JobId) {
        let now = self.time;
        let mut paused = false;
        let mut active = false;
        if let Some(j) = self.job_mut(id) {
            match j.state {
                JobState::Paused => {
                    let _ = std::fs::remove_dir_all(j.request.temp_dir());
                    j.state = JobState::Cancelled;
                    j.finished = Some(now);
                    j.speed = 0.0;
                    j.eta = 0.0;
                    j.pausing = false;
                    j.cancel_requested = false;
                    if let Some(pl) = j.playlist.as_mut() {
                        pl.suspend_current();
                        if pl.done() == 0 {
                            let _ = std::fs::remove_dir(&pl.folder_path);
                        }
                    }
                    j.log.push("[tubedock] Cancelled".into());
                    paused = true;
                }
                JobState::Queued | JobState::Running | JobState::Post(_) => {
                    j.cancel_requested = true;
                    active = true;
                }
                _ => {}
            }
        }
        if paused || !active {
            return;
        }
        self.engine.cancel(id);
        if let Some(j) = self.job_mut(id) {
            if matches!(j.state, JobState::Queued) {
                // Engine will confirm shortly; give immediate feedback.
                j.state = JobState::Cancelled;
                j.pausing = false;
                j.finished = Some(now);
            }
        }
    }

    pub fn pause_job(&mut self, id: JobId) {
        let mut requested = false;
        if let Some(j) = self.job_mut(id) {
            if matches!(j.state, JobState::Queued | JobState::Running)
                && !j.pausing
                && !j.cancel_requested
            {
                j.pausing = true;
                j.log.push("[tubedock] Pausing…".into());
                requested = true;
            }
        }
        if requested {
            self.engine.pause(id);
        }
    }

    pub fn resume_job(&mut self, id: JobId, ctx: &Context) {
        let mut request = None;
        if let Some(j) = self.job_mut(id) {
            // Resume only after the engine has confirmed the pause.
            if j.state != JobState::Paused {
                return;
            }
            j.state = JobState::Queued;
            j.pausing = false;
            j.cancel_requested = false;
            j.finished = None;
            j.speed = 0.0;
            j.eta = 0.0;
            if let Some(pl) = j.playlist.as_mut() {
                pl.suspend_current();
            }
            j.log.push("[tubedock] Resuming…".into());
            request = Some(j.request.clone());
        }
        if let Some(req) = request {
            self.engine.resume(req);
            ctx.request_repaint();
        }
    }

    pub fn retry_job(&mut self, id: JobId, ctx: &Context) {
        if let Some(j) = self.job_mut(id) {
            j.state = JobState::Queued;
            j.pausing = false;
            j.cancel_requested = false;
            j.progress = 0.0;
            j.speed = 0.0;
            j.eta = 0.0;
            j.downloaded = 0.0;
            j.total = 0.0;
            j.log.clear();
            j.file = None;
            j.finished = None;
            j.show_items = false;
            if let Some(pl) = j.playlist.as_mut() {
                pl.reset_pending();
            }
        }
        let info = self
            .jobs
            .iter()
            .find(|j| j.id == id)
            .map(|j| (j.url.clone(), j.playlist.as_ref().map(|p| p.folder.clone())));
        if let Some((url, playlist_dir)) = info {
            let req = self.make_request(id, &url, playlist_dir);
            if let Some(j) = self.job_mut(id) {
                j.request = req.clone();
            }
            self.engine.enqueue(req);
        }
        ctx.request_repaint();
    }

    pub fn remove_job(&mut self, id: JobId) {
        let mut paused_temp = None;
        let mut active = false;
        if let Some(j) = self.jobs.iter().find(|j| j.id == id) {
            if j.state == JobState::Paused {
                paused_temp = Some(j.request.temp_dir());
            } else if matches!(
                j.state,
                JobState::Queued | JobState::Running | JobState::Post(_)
            ) {
                active = true;
            }
        }
        if let Some(tmp) = paused_temp {
            let _ = std::fs::remove_dir_all(tmp);
        }
        if active {
            // Stop any process still running for this card.
            self.engine.cancel(id);
        }
        self.jobs.retain(|j| j.id != id);
    }

    pub fn open_dir(&self, dir: &Path) {
        let _ = std::fs::create_dir_all(dir);
        let _ = Command::new("xdg-open")
            .arg(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }

    pub fn open_folder(&self, file: Option<&str>) {
        let dir: PathBuf = match file {
            Some(f) => Path::new(f)
                .parent()
                .filter(|p| p.is_dir())
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| PathBuf::from(&self.cfg.download_dir)),
            None => PathBuf::from(&self.cfg.download_dir),
        };
        self.open_dir(&dir);
    }

    pub fn open_settings(&mut self) {
        self.settings_draft = self.cfg.clone();
        self.show_settings = true;
    }

    pub fn save_settings(&mut self, ctx: &Context) {
        let mut d = self.settings_draft.clone();
        d.concurrency = d.concurrency.clamp(1, 8);
        d.accent = d.accent.min(crate::config::ACCENTS.len() - 1);
        if d.download_dir.trim().is_empty() {
            d.download_dir = Config::default().download_dir;
        }
        let accent_changed = d.accent != self.cfg.accent;
        let tools_changed = d.ytdlp_path != self.cfg.ytdlp_path || d.ffmpeg_path != self.cfg.ffmpeg_path;
        self.cfg = d;
        self.cfg.save();
        self.engine.set_concurrency(self.cfg.concurrency);
        if accent_changed {
            self.pal = Palette::from_index(self.cfg.accent);
            ctx.data_mut(|d| d.insert_temp(Id::new("td-palette"), self.pal));
            theme::apply(ctx, &self.pal);
        }
        if tools_changed || accent_changed {
            engine::spawn_deps(
                self.engine.evt_tx.clone(),
                self.ytdlp_bin(),
                Self::bin(&self.cfg.ffmpeg_path, "ffmpeg"),
            );
        }
        self.show_settings = false;
        self.toast("Settings saved", ToastKind::Ok);
    }

    // ───────────────────────── Events ─────────────────────────

    fn poll_events(&mut self, ctx: &Context) {
        let mut batch = Vec::new();
        while let Ok(ev) = self.engine.events.try_recv() {
            batch.push(ev);
        }
        for ev in batch {
            match ev {
                EngineEvent::Started(id) => {
                    if let Some(j) = self.job_mut(id) {
                        if matches!(j.state, JobState::Queued) {
                            j.state = JobState::Running;
                        }
                    }
                }
                EngineEvent::Progress { id, p } => {
                    if let Some(j) = self.job_mut(id) {
                        j.speed = p.speed;
                        j.eta = p.eta;
                        j.downloaded = p.downloaded;
                        j.total = p.total;
                        if let Some(pl) = j.playlist.as_mut() {
                            let frac = p.percent.clamp(0.0, 1.0);
                            pl.current_frac = frac;
                            let completed = (pl.done() + pl.failed()) as f32;
                            let total = pl.total.max(1) as f32;
                            j.progress = ((completed + frac) / total).clamp(0.0, 1.0);
                        } else {
                            j.progress = p.percent;
                        }
                        if matches!(j.state, JobState::Post(_) | JobState::Queued) {
                            j.state = JobState::Running;
                        }
                    }
                }
                EngineEvent::ItemStarted { id, index, total } => {
                    if let Some(j) = self.job_mut(id) {
                        if let Some(pl) = j.playlist.as_mut() {
                            pl.ensure_total(total);
                            if let Some(it) = pl.item_mut(index) {
                                if matches!(it.status, ItemStatus::Pending | ItemStatus::Running) {
                                    it.status = ItemStatus::Running;
                                }
                            }
                            pl.current = Some(index);
                            pl.current_frac = 0.0;
                            let completed = (pl.done() + pl.failed()) as f32;
                            let total_f = pl.total.max(1) as f32;
                            j.speed = 0.0;
                            j.eta = 0.0;
                            j.downloaded = 0.0;
                            j.total = 0.0;
                            j.progress = (completed / total_f).clamp(0.0, 1.0);
                            if !matches!(
                                j.state,
                                JobState::Paused | JobState::Done | JobState::Failed(_) | JobState::Cancelled
                            ) {
                                j.state = JobState::Running;
                            }
                        }
                    }
                }
                EngineEvent::ItemDone { id, index, file, already } => {
                    if let Some(f) = file {
                        if let Some(j) = self.job_mut(id) {
                            j.file = Some(f);
                        }
                    }
                    if let Some(j) = self.job_mut(id) {
                        if let Some(pl) = j.playlist.as_mut() {
                            if let Some(it) = pl.item_mut(index) {
                                it.status = ItemStatus::Done { already };
                            }
                            if pl.current == Some(index) {
                                pl.current = None;
                                pl.current_frac = 0.0;
                            }
                            let completed = (pl.done() + pl.failed()) as f32;
                            let total_f = pl.total.max(1) as f32;
                            j.progress = (completed / total_f).clamp(0.0, 1.0);
                        }
                    }
                }
                EngineEvent::ItemFailed { id, index, error } => {
                    if let Some(j) = self.job_mut(id) {
                        if let Some(pl) = j.playlist.as_mut() {
                            if let Some(it) = pl.item_mut(index) {
                                it.status = ItemStatus::Failed(error);
                            }
                            if pl.current == Some(index) {
                                pl.current = None;
                                pl.current_frac = 0.0;
                            }
                            let completed = (pl.done() + pl.failed()) as f32;
                            let total_f = pl.total.max(1) as f32;
                            j.progress = (completed / total_f).clamp(0.0, 1.0);
                        }
                    }
                }
                EngineEvent::Phase { id, text } => {
                    if let Some(j) = self.job_mut(id) {
                        let terminal = matches!(
                            j.state,
                            JobState::Paused | JobState::Done | JobState::Failed(_) | JobState::Cancelled
                        );
                        if !terminal {
                            if text == "Downloading" || text.starts_with("Downloading item") {
                                j.state = JobState::Running;
                            } else if text.starts_with("Downloading") && text.contains("playlist") {
                                j.state = JobState::Post(text);
                            } else {
                                j.state = JobState::Post(text);
                            }
                        }
                    }
                }
                EngineEvent::Log { id, line } => {
                    if let Some(j) = self.job_mut(id) {
                        if j.log.len() >= 600 {
                            j.log.drain(0..150);
                        }
                        j.log.push(line);
                    }
                }
                EngineEvent::Finished { id, outcome } => {
                    let mut notice: Option<(String, ToastKind)> = None;
                    let now = self.time;
                    if let Some(j) = self.job_mut(id) {
                        let cancel_requested = j.cancel_requested;
                        j.finished = Some(now);
                        j.speed = 0.0;
                        j.pausing = false;
                        j.cancel_requested = false;
                        match &outcome {
                            Outcome::Success { path } => {
                                j.state = JobState::Done;
                                j.progress = 1.0;
                                if let Some(p) = path {
                                    j.file = Some(p.clone());
                                }
                                j.log.push("[tubedock] Finished successfully".into());
                                if let Some(pl) = j.playlist.as_mut() {
                                    pl.finalize_pending_as_failed();
                                    let done = pl.done();
                                    let failed = pl.failed();
                                    let total = pl.total;
                                    let folder = pl.folder.clone();
                                    if failed > 0 {
                                        j.show_items = true;
                                        notice = Some((
                                            format!(
                                                "Playlist finished · {done} of {total} saved · {failed} failed"
                                            ),
                                            ToastKind::Info,
                                        ));
                                    } else {
                                        notice = Some((
                                            format!("Playlist saved · {done} videos · {folder}"),
                                            ToastKind::Ok,
                                        ));
                                    }
                                } else {
                                    notice = Some((format!("Saved · {}", truncate(&j.title, 48)), ToastKind::Ok));
                                }
                            }
                            Outcome::Failed(msg) => {
                                j.state = JobState::Failed(msg.clone());
                                j.log.push(format!("[tubedock] Failed: {msg}"));
                                if let Some(pl) = j.playlist.as_mut() {
                                    pl.finalize_pending_as_failed();
                                    j.show_items = true;
                                    if pl.done() == 0 {
                                        // Nothing landed in the folder: remove it if we left it empty.
                                        let _ = std::fs::remove_dir(&pl.folder_path);
                                    }
                                    let failed = pl.failed();
                                    notice = Some((
                                        format!("Playlist failed · {} · {failed} videos failed", truncate(&j.title, 36)),
                                        ToastKind::Err,
                                    ));
                                } else {
                                    notice = Some((format!("Failed · {}", truncate(&j.title, 48)), ToastKind::Err));
                                }
                            }
                            Outcome::Cancelled => {
                                j.state = JobState::Cancelled;
                                if let Some(pl) = j.playlist.as_mut() {
                                    // An interrupted video is not finished: put it back to pending.
                                    for it in &mut pl.items {
                                        if matches!(it.status, ItemStatus::Running) {
                                            it.status = ItemStatus::Pending;
                                        }
                                    }
                                    pl.current = None;
                                    pl.current_frac = 0.0;
                                    if pl.done() == 0 {
                                        // No finished files yet: drop the empty folder too.
                                        let _ = std::fs::remove_dir(&pl.folder_path);
                                    }
                                }
                                j.log.push("[tubedock] Cancelled".into());
                            }
                            Outcome::Paused => {
                                if cancel_requested {
                                    // Cancel won the race against pause confirmation.
                                    let _ = std::fs::remove_dir_all(j.request.temp_dir());
                                    j.state = JobState::Cancelled;
                                    j.eta = 0.0;
                                    if let Some(pl) = j.playlist.as_mut() {
                                        pl.suspend_current();
                                        if pl.done() == 0 {
                                            let _ = std::fs::remove_dir(&pl.folder_path);
                                        }
                                    }
                                    j.log.push("[tubedock] Cancelled".into());
                                } else {
                                    j.finished = None;
                                    j.state = JobState::Paused;
                                    j.eta = 0.0;
                                    if let Some(pl) = j.playlist.as_mut() {
                                        pl.suspend_current();
                                    }
                                    j.log.push("[tubedock] Paused".into());
                                }
                            }
                        }
                    }
                    if let Some((m, k)) = notice {
                        self.toast(m, k);
                    }
                }
                EngineEvent::Meta { req, result } => {
                    let loading = match &self.analysis {
                        Analysis::Loading { req: r, url } if *r == req => Some(url.clone()),
                        _ => None,
                    };
                    if let Some(url) = loading {
                        let mut auto_start = false;
                        match result {
                            Ok(info) => {
                                let first = extract_urls(&self.url_input).into_iter().next().unwrap_or_default();
                                if first == url {
                                    if let Some(tu) = &info.thumbnail {
                                        let treq = self.next_req;
                                        self.next_req += 1;
                                        self.thumb_targets.insert(treq, ThumbTarget::Preview);
                                        self.preview_thumb = None;
                                        media::spawn_thumb(self.engine.evt_tx.clone(), treq, tu.clone());
                                    }
                                    self.analysis = Analysis::Ready { url, info };
                                    if self.pending_download {
                                        self.pending_download = false;
                                        auto_start = true;
                                    }
                                } else {
                                    self.analysis = Analysis::Idle;
                                    self.pending_download = false;
                                }
                            }
                            Err(msg) => {
                                // If the user already pressed Download, let yt-dlp
                                // try anyway and report the real error.
                                if self.pending_download {
                                    self.pending_download = false;
                                    auto_start = true;
                                }
                                self.analysis = Analysis::Error { url, msg };
                            }
                        }
                        if auto_start {
                            self.start_download(ctx);
                        }
                    }
                }
                EngineEvent::Thumb { req, result } => {
                    match result {
                        Ok(t) => {
                            let handle = ctx.load_texture(
                                format!("td-thumb-{req}"),
                                egui::ColorImage::from_rgba_unmultiplied(
                                    [t.width as usize, t.height as usize],
                                    &t.rgba,
                                ),
                                egui::TextureOptions::LINEAR,
                            );
                            match self.thumb_targets.remove(&req) {
                                Some(ThumbTarget::Preview) => self.preview_thumb = Some(handle),
                                Some(ThumbTarget::Job(id)) => {
                                    if let Some(j) = self.job_mut(id) {
                                        j.thumb = Some(handle);
                                    }
                                }
                                None => {}
                            }
                        }
                        Err(_) => {
                            self.thumb_targets.remove(&req);
                        }
                    }
                }
                EngineEvent::Deps(d) => {
                    self.deps = d;
                }
                EngineEvent::UpdateDone(msg) => {
                    self.update_running = false;
                    let lower = msg.to_lowercase();
                    let ok = !lower.contains("failed") && !lower.contains("error");
                    self.toast(msg, if ok { ToastKind::Ok } else { ToastKind::Err });
                    engine::spawn_deps(
                        self.engine.evt_tx.clone(),
                        self.ytdlp_bin(),
                        Self::bin(&self.cfg.ffmpeg_path, "ffmpeg"),
                    );
                }
            }
        }
    }

    fn handle_paste(&mut self, ctx: &Context) {
        if !self.awaiting_paste {
            return;
        }
        let pasted = ctx.input(|i| {
            i.events.iter().find_map(|e| {
                if let egui::Event::Paste(s) = e {
                    Some(s.clone())
                } else {
                    None
                }
            })
        });
        if let Some(s) = pasted {
            self.awaiting_paste = false;
            let s = s.trim().to_string();
            if !s.is_empty() && !self.url_input.contains(&s) {
                self.push_url_text(&s);
                self.start_analysis(ctx);
            }
        }
    }

    pub fn push_url_text(&mut self, text: &str) {
        if !self.url_input.is_empty() && !self.url_input.ends_with('\n') {
            self.url_input.push('\n');
        }
        self.url_input.push_str(text);
    }

    fn handle_shortcuts(&mut self, ctx: &Context) {
        if ctx.wants_keyboard_input() && self.show_settings {
            return;
        }
        let ctrl_enter = ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
        if ctrl_enter && !self.show_settings && !self.picker.open {
            self.start_download(ctx);
        }
    }

    fn check_input_changed(&mut self) {
        let first = extract_urls(&self.url_input).into_iter().next().unwrap_or_default();
        match &self.analysis {
            Analysis::Ready { url, .. } | Analysis::Error { url, .. } if *url != first => {
                self.analysis = Analysis::Idle;
                self.preview_thumb = None;
                self.pending_download = false;
            }
            Analysis::Loading { url, .. } if *url != first => {
                self.pending_download = false;
            }
            _ => {}
        }
    }

    // ───────────────────────── Top bar ─────────────────────────

    fn ui_topbar(&mut self, ctx: &Context) {
        let pal = self.pal;
        egui::TopBottomPanel::top("td-topbar")
            .exact_height(58.0)
            .frame(
                Frame::none()
                    .fill(pal.bg)
                    .inner_margin(Margin::symmetric(18.0, 0.0)),
            )
            .show_separator_line(false)
            .show(ctx, |ui| {
                let full = ui.max_rect();
                ui.painter().hline(
                    full.x_range(),
                    (full.bottom() - 0.5).round(),
                    Stroke::new(1.0_f32, pal.border),
                );
                ui.horizontal_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                    widgets::paint_logo(ui.painter(), r, &pal);
                    ui.add_space(4.0);
                    ui.label(RichText::new("TubeDock").font(theme::bold(18.5)).color(pal.text));
                    ui.add_space(2.0);
                    ui.label(RichText::new("yt-dlp, but pleasant").size(12.5).color(pal.faint));

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let settings = widgets::icon_button(
                            ui,
                            Icon::Sliders,
                            BtnKind::Secondary,
                            Vec2::new(36.0, 32.0),
                            true,
                        )
                        .on_hover_text("Settings");
                        if settings.clicked() {
                            self.open_settings();
                        }
                        ui.add_space(4.0);

                        // ffmpeg status
                        let (ok, text) = match &self.deps.ffmpeg_version {
                            Some(v) => (true, format!("ffmpeg {v}")),
                            None => (false, "ffmpeg missing".to_string()),
                        };
                        dep_chip(ui, ok, &text, &pal).on_hover_text(
                            "ffmpeg merges video + audio and converts formats. Set its path in Settings → Tools.",
                        );
                        // yt-dlp status
                        let (ok, text) = match &self.deps.ytdlp_version {
                            Some(v) => (true, format!("yt-dlp {v}")),
                            None => (false, "yt-dlp not found".to_string()),
                        };
                        dep_chip(ui, ok, &text, &pal).on_hover_text(
                            "The download engine. Install it or set its path in Settings → Tools.",
                        );
                        // JavaScript runtime warning (needed for YouTube)
                        if self.deps.js_runtime.is_none() {
                            dep_chip(ui, false, "No JS runtime", &pal).on_hover_text(
                                "YouTube needs Deno 2.3+ so yt-dlp can solve JavaScript challenges. Without it, downloads may fail with HTTP 403. Install Deno, then click Re-check in Settings → Tools.",
                            );
                        }
                    });
                });
            });
    }

    // ───────────────────────── Sidebar ─────────────────────────

    fn ui_sidebar(&mut self, ctx: &Context) {
        let pal = self.pal;
        egui::SidePanel::left("td-sidebar")
            .resizable(false)
            .exact_width(412.0)
            .frame(Frame::none().fill(pal.panel))
            .show_separator_line(false)
            .show(ctx, |ui| {
                let full = ui.max_rect();
                ui.painter().vline(
                    (full.right() - 0.5).round(),
                    full.y_range(),
                    Stroke::new(1.0_f32, pal.border),
                );
                // Pinned footer: destination + primary action, always visible.
                egui::TopBottomPanel::bottom("td-sidebar-action")
                    .exact_height(110.0)
                    .frame(
                        Frame::none()
                            .fill(pal.panel)
                            .inner_margin(Margin::symmetric(16.0, 10.0)),
                    )
                    .show_separator_line(false)
                    .show_inside(ui, |ui| {
                        let r = ui.max_rect();
                        ui.painter().hline(
                            (r.left() - 16.0)..=(r.right() + 16.0),
                            (r.top() + 0.5).round(),
                            Stroke::new(1.0_f32, pal.border),
                        );
                        self.ui_destination(ui);
                        ui.add_space(8.0);
                        self.ui_download_button(ui, ctx);
                        ui.add_space(2.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("Ctrl + Enter starts the download")
                                    .size(11.0)
                                    .color(pal.faint),
                            );
                        });
                    });

                ScrollArea::vertical()
                    .id_salt("td-sidebar-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        Frame::none()
                            .inner_margin(Margin::symmetric(16.0, 10.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                self.ui_sidebar_link(ui, ctx);
                                ui.add_space(10.0);
                                self.ui_options(ui);
                                ui.add_space(4.0);
                            });
                    });
            });
    }

    // ───────────────────────── Status bar ─────────────────────────

    fn ui_statusbar(&mut self, ctx: &Context) {
        let pal = self.pal;
        egui::TopBottomPanel::bottom("td-statusbar")
            .exact_height(34.0)
            .frame(
                Frame::none()
                    .fill(pal.panel)
                    .inner_margin(Margin::symmetric(16.0, 0.0)),
            )
            .show_separator_line(false)
            .show(ctx, |ui| {
                let full = ui.max_rect();
                ui.painter().hline(
                    full.x_range(),
                    (full.top() + 0.5).round(),
                    Stroke::new(1.0_f32, pal.border),
                );
                ui.horizontal_centered(|ui| {
                    let active = self.active_count();
                    let speed = self.total_speed();
                    if active > 0 {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                        widgets::spinner(
                            ui.painter(),
                            r.center(),
                            6.0,
                            self.time,
                            pal.accent,
                            pal.border,
                        );
                        let mut txt = format!("{active} downloading");
                        if speed > 0.0 {
                            txt.push_str(&format!(" · {}", media::fmt_speed(speed)));
                        }
                        ui.label(RichText::new(txt).size(12.0).color(pal.muted));
                    } else {
                        ui.label(
                            RichText::new("Ready")
                                .size(12.0)
                                .color(pal.muted),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let resp = widgets::button_sized(
                            ui,
                            "Open downloads folder",
                            Some(Icon::Folder),
                            BtnKind::Ghost,
                            Vec2::new(178.0, 26.0),
                            true,
                        );
                        if resp.clicked() {
                            self.open_folder(None);
                        }
                    });
                });
            });
    }

    // ───────────────────────── Toasts ─────────────────────────

    fn ui_toasts(&mut self, ctx: &Context) {
        let pal = self.pal;
        let now = self.time;
        self.toasts.retain(|t| now - t.born < 4.6);
        if self.toasts.is_empty() {
            return;
        }
        egui::Area::new(Id::new("td-toasts"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_BOTTOM, [-18.0, -46.0])
            .interactable(false)
            .show(ctx, |ui| {
                ui.with_layout(Layout::bottom_up(Align::RIGHT), |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    for t in &self.toasts {
                        let age = now - t.born;
                        let fade_in = (age / 0.18).clamp(0.0, 1.0) as f32;
                        let fade_out = ((4.6 - age) / 0.45).clamp(0.0, 1.0) as f32;
                        let a = fade_in.min(fade_out);
                        let (icon, col) = match t.kind {
                            ToastKind::Ok => (Icon::Check, pal.ok),
                            ToastKind::Err => (Icon::Alert, pal.err),
                            ToastKind::Info => (Icon::Info, pal.accent),
                        };
                        ui.scope(|ui| {
                            ui.set_opacity(a);
                            Frame::none()
                                .fill(pal.card_hi)
                                .stroke(Stroke::new(1.0_f32, pal.border_hi))
                                .rounding(egui::Rounding::same(11.0))
                                .inner_margin(Margin::symmetric(12.0, 9.0))
                                .shadow(egui::epaint::Shadow {
                                    offset: Vec2::new(0.0, 8.0),
                                    blur: 24.0,
                                    spread: 0.0,
                                    color: egui::Color32::from_black_alpha(120),
                                })
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                                        icon.paint(ui.painter(), r, col, 1.05);
                                        ui.add_space(2.0);
                                        text::label_wrapped(
                                            ui,
                                            &t.text,
                                            egui::FontId::proportional(13.0),
                                            pal.text,
                                        );
                                    });
                                });
                        });
                    }
                });
            });
    }
}

impl Drop for TubeDock {
    fn drop(&mut self) {
        // Persistence is out of scope: paused jobs only live for this session,
        // so clean up their temporary fragments when the app exits.
        for j in &self.jobs {
            if matches!(j.state, JobState::Paused) {
                let _ = std::fs::remove_dir_all(j.request.temp_dir());
            }
        }
    }
}

impl eframe::App for TubeDock {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f64().clamp(0.0, 0.1);
        self.last_frame = now;
        self.time += dt;

        self.poll_events(ctx);
        self.handle_paste(ctx);
        self.handle_shortcuts(ctx);
        self.check_input_changed();

        // Order matters: top and bottom bars first so the side panel fits between them.
        self.ui_topbar(ctx);
        self.ui_statusbar(ctx);
        self.ui_sidebar(ctx);

        let pal = self.pal;
        egui::CentralPanel::default()
            .frame(Frame::none().fill(pal.bg))
            .show(ctx, |ui| {
                self.ui_queue(ui, ctx);
            });

        self.ui_toasts(ctx);

        if self.show_settings {
            self.ui_settings(ctx);
        }

        let pal = self.pal;
        if let Some(path) = self.picker.show(ctx, &pal) {
            let dir = path.to_string_lossy().to_string();
            match self.picker.target {
                PickerTarget::Destination => {
                    self.cfg.download_dir = dir;
                    self.cfg.save();
                }
                PickerTarget::SettingsDir => {
                    self.settings_draft.download_dir = dir;
                }
            }
        }

        let busy = self.active_count() > 0
            || matches!(self.analysis, Analysis::Loading { .. })
            || !self.toasts.is_empty()
            || self.show_settings
            || self.picker.open
            || self.update_running
            || !self.thumb_targets.is_empty();
        if busy {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else {
            ctx.request_repaint_after(Duration::from_millis(400));
        }
    }
}

// ───────────────────────── Helpers ─────────────────────────

pub fn extract_urls(input: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in input.split_whitespace() {
        let tok = raw.trim_matches(|c: char| {
            matches!(c, '"' | '\'' | '<' | '>' | ',' | ';' | '(' | ')' | '[' | ']')
        });
        if tok.starts_with("http://") || tok.starts_with("https://") {
            if !out.iter().any(|u| u == tok) {
                out.push(tok.to_string());
            }
        }
    }
    out
}

fn pretty_url_title(url: &str) -> String {
    let no_scheme = url
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches("www.");
    truncate(no_scheme.trim_end_matches('/'), 64)
}

pub fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Read the clipboard using a helper binary; works on X11, XWayland and Wayland.
pub fn clipboard_text() -> Option<String> {
    let attempts: [(&str, &[&str]); 3] = [
        ("xclip", &["-o", "-selection", "clipboard"]),
        ("wl-paste", &["--no-newline"]),
        ("xsel", &["-ob"]),
    ];
    for (cmd, args) in attempts {
        if let Ok(out) = Command::new(cmd)
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).to_string();
                if !s.trim().is_empty() {
                    return Some(s);
                }
            }
        }
    }
    None
}

/// Small status pill (green/red dot + text) for dependencies.
pub fn dep_chip(ui: &mut Ui, ok: bool, text: &str, pal: &Palette) -> egui::Response {
    let font = theme::semibold(11.5);
    let galley = text::layout_text(ui.painter(), text, font, if ok { pal.muted } else { pal.err });
    let size = Vec2::new(galley.size().x + 30.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, egui::Rounding::same(13.0), if ok { pal.input } else { theme::alpha(pal.err, 26) });
    p.rect_stroke(
        rect.shrink(0.5),
        egui::Rounding::same(13.0),
        Stroke::new(1.0_f32, if ok { pal.border } else { theme::alpha(pal.err, 110) }),
    );
    p.circle_filled(
        egui::pos2(rect.left() + 13.0, rect.center().y),
        3.2,
        if ok { pal.ok } else { pal.err },
    );
    p.galley(
        egui::pos2(rect.left() + 21.0, rect.center().y - galley.size().y / 2.0),
        galley,
        if ok { pal.muted } else { pal.err },
    );
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(index: usize, title: &str, status: ItemStatus) -> PlaylistItemState {
        PlaylistItemState {
            index,
            title: title.into(),
            status,
        }
    }

    #[test]
    fn playlist_suspend_keeps_saved_and_failed_items() {
        let mut pl = PlaylistJob {
            folder: "Course".into(),
            folder_path: PathBuf::from("/tmp/Course"),
            total: 4,
            current: Some(3),
            current_frac: 0.4,
            items: vec![
                item(1, "One", ItemStatus::Done { already: false }),
                item(2, "Two", ItemStatus::Done { already: true }),
                item(3, "Three", ItemStatus::Running),
                item(4, "Four", ItemStatus::Failed("Unavailable".into())),
            ],
        };

        pl.suspend_current();

        assert!(matches!(pl.items[0].status, ItemStatus::Done { already: false }));
        assert!(matches!(pl.items[1].status, ItemStatus::Done { already: true }));
        assert!(matches!(pl.items[2].status, ItemStatus::Pending));
        assert!(matches!(pl.items[3].status, ItemStatus::Failed(_)));
        assert_eq!(pl.current, None);
        assert_eq!(pl.current_frac, 0.0);
    }
}
