use crate::app::{
    extract_urls, truncate, Analysis, Filter, ItemStatus, Job, JobState, PlaylistJob, ToastKind, TubeDock,
};
use crate::config::ACCENTS;
use crate::engine::{self, Container, Preset};
use crate::media::{fmt_bytes, fmt_duration, fmt_speed, MediaInfo};
use crate::picker::{shorten_path, PickerTarget};
use crate::text;
use crate::theme::{self, alpha, gradient_round_rect, mix, semibold, Palette};
use crate::widgets::{self, button, button_sized, chip, chip_sized, icon_button, toggle_row, BtnKind, Icon};
use egui::{
    Align, Align2, Color32, Context, CursorIcon, FontId, Frame, Id, Layout, Margin, Response,
    RichText, Rounding, ScrollArea, Sense, Stroke, Ui, Vec2,
};
use std::path::Path;

pub enum JobAction {
    Pause,
    Resume,
    Cancel,
    Retry,
    Remove,
    OpenFolder,
}

// ───────────────────────────── Sidebar: link card ─────────────────────────────

enum Preview {
    Idle,
    Loading(String),
    Error(String),
    Ready(MediaInfo),
}

impl TubeDock {
    pub(crate) fn ui_sidebar_link(&mut self, ui: &mut Ui, ctx: &Context) {
        let pal = self.pal;
        card_frame(ui, &pal, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("NEW DOWNLOAD").font(semibold(10.5)).color(pal.faint));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let n = extract_urls(&self.url_input).len();
                    if n > 1 {
                        text::label_line(
                            ui,
                            &format!("{n} links detected"),
                            FontId::proportional(11.0),
                            mix(pal.accent, Color32::WHITE, 0.35),
                        );
                    }
                });
            });

            // URL input
            let focused = self.url_focused;
            let (stroke_col, stroke_w) = if focused {
                (pal.accent, 1.5_f32)
            } else {
                (pal.border, 1.0_f32)
            };
            let enter_pressed = focused
                && ui.input(|i| {
                    i.key_pressed(egui::Key::Enter) && !i.modifiers.shift && !i.modifiers.command
                });
            let resp = Frame::none()
                .fill(pal.input)
                .rounding(Rounding::same(10.0))
                .stroke(Stroke::new(stroke_w, stroke_col))
                .inner_margin(Margin::symmetric(11.0, 8.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        egui::TextEdit::multiline(&mut self.url_input)
                            .id(Id::new("td-url-input"))
                            .frame(false)
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .hint_text("Paste a video or playlist link…")
                            .font(FontId::proportional(13.0)),
                    )
                })
                .inner;
            self.url_focused = resp.has_focus();

            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if button_sized(
                    ui,
                    "Paste",
                    Some(Icon::Paste),
                    BtnKind::Secondary,
                    Vec2::new(80.0, 30.0),
                    true,
                )
                .on_hover_text("Paste from clipboard and analyze")
                .clicked()
                {
                    match crate::app::clipboard_text() {
                        Some(text) => {
                            let t = text.trim().to_string();
                            if !t.is_empty() {
                                self.push_url_text(&t);
                                self.start_analysis(ctx);
                            }
                        }
                        None => {
                            self.awaiting_paste = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                        }
                    }
                }
                let has_text = !self.url_input.trim().is_empty();
                if button_sized(ui, "Clear", None, BtnKind::Ghost, Vec2::new(58.0, 30.0), has_text).clicked() {
                    self.url_input.clear();
                    self.analysis = Analysis::Idle;
                    self.preview_thumb = None;
                    self.pending_download = false;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let loading = matches!(self.analysis, Analysis::Loading { .. });
                    let label = if loading { "Analyzing…" } else { "Analyze" };
                    let icon = if loading { None } else { Some(Icon::Search) };
                    if button_sized(
                        ui,
                        label,
                        icon,
                        BtnKind::Soft,
                        Vec2::new(104.0, 30.0),
                        has_text && !loading,
                    )
                    .on_hover_text("Fetch title, thumbnail and available info")
                    .clicked()
                    {
                        self.start_analysis(ctx);
                    }
                });
            });
            if enter_pressed {
                while self.url_input.ends_with('\n') {
                    self.url_input.pop();
                }
                self.start_analysis(ctx);
            }

            // Analysis preview
            let preview = match &self.analysis {
                Analysis::Idle => Preview::Idle,
                Analysis::Loading { url, .. } => Preview::Loading(url.clone()),
                Analysis::Error { msg, .. } => Preview::Error(msg.clone()),
                Analysis::Ready { info, .. } => Preview::Ready(info.clone()),
            };
            match preview {
                Preview::Idle => {}
                Preview::Loading(url) => {
                    ui.add_space(8.0);
                    Frame::none()
                        .fill(pal.input)
                        .rounding(Rounding::same(10.0))
                        .inner_margin(Margin::same(10.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                                widgets::spinner(ui.painter(), r.center(), 9.0, self.time, pal.accent, pal.border);
                                ui.add_space(2.0);
                                ui.vertical(|ui| {
                                    ui.label(RichText::new("Reading link…").font(semibold(13.0)).color(pal.text));
                                    let url_short = truncate(&url, 44);
                                    text::label_truncated(
                                        ui,
                                        &url_short,
                                        FontId::proportional(11.5),
                                        pal.faint,
                                    );
                                });
                            });
                        });
                }
                Preview::Error(msg) => {
                    ui.add_space(8.0);
                    Frame::none()
                        .fill(alpha(pal.err, 22))
                        .stroke(Stroke::new(1.0_f32, alpha(pal.err, 80)))
                        .rounding(Rounding::same(10.0))
                        .inner_margin(Margin::same(10.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_top(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                                Icon::Alert.paint(ui.painter(), r, pal.err, 1.0);
                                ui.add_space(2.0);
                                text::label_wrapped(
                                    ui,
                                    &msg,
                                    FontId::proportional(12.5),
                                    mix(pal.err, Color32::WHITE, 0.5),
                                );
                            });
                            ui.add_space(6.0);
                            if button_sized(
                                ui,
                                "Try again",
                                Some(Icon::Refresh),
                                BtnKind::Soft,
                                Vec2::new(106.0, 28.0),
                                true,
                            )
                            .clicked()
                            {
                                self.start_analysis(ctx);
                            }
                        });
                }
                Preview::Ready(info) => {
                    ui.add_space(8.0);
                    let is_pl = info.is_playlist();
                    let facts = info.facts();
                    let dur = if !is_pl && !info.live { info.duration.map(fmt_duration) } else { None };
                    Frame::none()
                        .fill(pal.input)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .rounding(Rounding::same(10.0))
                        .inner_margin(Margin::same(9.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::new(122.0, 68.0), Sense::hover());
                                thumb_image(ui, r, self.preview_thumb.as_ref(), &pal, Icon::Play, dur.as_deref());
                                ui.add_space(2.0);
                                ui.vertical(|ui| {
                                    ui.set_width(ui.available_width());
                                    ui.add_space(1.0);
                                    text::label_truncated(
                                        ui,
                                        &info.title,
                                        semibold(13.0),
                                        pal.text,
                                    );
                                    if let Some(up) = &info.uploader {
                                        text::label_truncated(
                                            ui,
                                            up,
                                            FontId::proportional(12.0),
                                            pal.muted,
                                        );
                                    }
                                    ui.add_space(3.0);
                                    if is_pl {
                                        let n = info.entries.unwrap_or(0);
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            widgets::pill(
                                                ui,
                                                &format!("PLAYLIST · {} {}", n, if n == 1 { "video" } else { "videos" }),
                                                mix(pal.accent, Color32::WHITE, 0.5),
                                                alpha(pal.accent, 44),
                                            );
                                        });
                                        if self.cfg.playlist {
                                            let folder = engine::sanitize_component(&info.title);
                                            let saves = format!("Saves to {folder}/");
                                            text::label_truncated(
                                                ui,
                                                &saves,
                                                FontId::proportional(11.0),
                                                pal.faint,
                                            )
                                            .on_hover_text(text::display_text(&format!("{folder}/")));
                                        } else {
                                            text::label_truncated(
                                                ui,
                                                "Playlist downloads are turned off",
                                                FontId::proportional(11.0),
                                                pal.warn,
                                            );
                                        }
                                    }
                                    let unavailable = info
                                        .playlist_items
                                        .iter()
                                        .filter(|e| e.unavailable)
                                        .count();
                                    if is_pl && unavailable > 0 {
                                        let msg = format!(
                                            "{unavailable} unavailable {} will be skipped automatically",
                                            if unavailable == 1 { "video" } else { "videos" }
                                        );
                                        text::label_truncated(
                                            ui,
                                            &msg,
                                            FontId::proportional(11.0),
                                            pal.warn,
                                        );
                                    }
                                    if !facts.is_empty() {
                                        text::label_truncated(
                                            ui,
                                            &facts,
                                            FontId::proportional(11.5),
                                            pal.faint,
                                        );
                                    }
                                });
                            });
                        });
                }
            }
        });
    }

    // ───────────────────────────── Sidebar: options ─────────────────────────────

    pub(crate) fn ui_options(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let mut changed = false;
        let mut open_advanced = self.show_advanced;
        card_frame(ui, &pal, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.label(RichText::new("QUALITY").font(semibold(10.5)).color(pal.faint));
            let gap = 6.0;
            let avail = ui.available_width();
            let cw = ((avail - gap * 2.0) / 3.0).floor();
            for row in Preset::ALL.chunks(3) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for p in row {
                        let selected = self.cfg.preset == *p;
                        if chip_sized(ui, p.label(), selected, Vec2::new(cw, 32.0), true).clicked() {
                            if self.cfg.preset != *p {
                                self.cfg.preset = *p;
                                changed = true;
                            }
                        }
                    }
                });
            }
            if self.cfg.preset == Preset::Custom {
                ui.add_space(4.0);
                if field(ui, &pal, "", "Format selector, e.g. bv*[height<=1080]+ba/b", &mut self.cfg.custom_format).changed() {
                    changed = true;
                }
            }
            if self.cfg.preset.is_audio() {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                    Icon::Music.paint(ui.painter(), r, pal.faint, 0.95);
                    ui.label(
                        RichText::new("Audio only — extracted with ffmpeg")
                            .size(11.5)
                            .color(pal.faint),
                    );
                });
            } else if self.cfg.preset != Preset::Custom {
                ui.add_space(6.0);
                ui.label(RichText::new("CONTAINER").font(semibold(10.5)).color(pal.faint));
                // Four containers share the row width (using the 3-column
                // preset width here overflowed the card and pushed the
                // toggle switches off-screen).
                let cw4 = ((avail - gap * 3.0) / 4.0).floor();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for c in Container::ALL {
                        let selected = self.cfg.container == c;
                        if chip_sized(ui, c.label(), selected, Vec2::new(cw4, 30.0), true).clicked() {
                            if self.cfg.container != c {
                                self.cfg.container = c;
                                changed = true;
                            }
                        }
                    }
                });
            }

            ui.add_space(6.0);
            widgets::divider(ui);
            ui.add_space(0.0);

            changed |= toggle_row(ui, "Playlist", "Download every video in a linked playlist", &mut self.cfg.playlist);
            if self.cfg.playlist {
                changed |= toggle_row_inner(
                    ui,
                    "Number videos in playlist order",
                    "Save as 001 - Title, 002 - Title… in one folder",
                    &mut self.cfg.number_playlist,
                );
            }
            if !self.cfg.preset.is_audio() {
                changed |= toggle_row(ui, "Subtitles", "Embed English subtitles into the video", &mut self.cfg.subtitles);
                if self.cfg.subtitles {
                    changed |= toggle_row_inner(ui, "Auto-generated", "Include automatic captions", &mut self.cfg.auto_subs);
                }
                changed |= toggle_row(ui, "Skip sponsors", "Cut SponsorBlock segments (uses ffmpeg)", &mut self.cfg.sponsorblock);
            }

            // Advanced toggle
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            if resp.clicked() {
                open_advanced = !open_advanced;
            }
            {
                let p = ui.painter();
                p.text(
                    egui::pos2(rect.left() + 2.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    "More options",
                    semibold(12.5),
                    if resp.hovered() { pal.text } else { pal.muted },
                );
                let ir = egui::Rect::from_center_size(egui::pos2(rect.right() - 12.0, rect.center().y), Vec2::splat(16.0));
                if open_advanced {
                    Icon::ChevronUp.paint(p, ir, pal.muted, 1.0);
                } else {
                    Icon::ChevronDown.paint(p, ir, pal.muted, 1.0);
                }
            }
            if open_advanced {
                changed |= toggle_row_inner(ui, "Embed thumbnail", "Use the video still as cover art", &mut self.cfg.embed_thumb);
                changed |= toggle_row_inner(ui, "Embed metadata", "Title, artist, description and chapters", &mut self.cfg.embed_meta);
                ui.add_space(2.0);
                if button_sized(ui, "All settings…", Some(Icon::Sliders), BtnKind::Soft, Vec2::new(128.0, 28.0), true).clicked() {
                    self.open_settings();
                }
            }
        });
        self.show_advanced = open_advanced;
        if changed {
            self.cfg.save();
        }
    }

    // ───────────────────────────── Sidebar: destination ─────────────────────────────

    pub(crate) fn ui_destination(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        let hovered = resp.hovered();
        let p = ui.painter();
        p.rect_filled(rect, Rounding::same(10.0), if hovered { mix(pal.input, pal.card_hi, 0.6) } else { pal.input });
        p.rect_stroke(
            rect.shrink(0.5),
            Rounding::same(10.0),
            Stroke::new(1.0_f32, if hovered { pal.border_hi } else { pal.border }),
        );
        let ir = egui::Rect::from_center_size(egui::pos2(rect.left() + 21.0, rect.center().y), Vec2::splat(18.0));
        Icon::Folder.paint(p, ir, if hovered { pal.accent } else { pal.muted }, 1.0);
        p.text(
            egui::pos2(rect.left() + 39.0, rect.center().y - 6.0),
            Align2::LEFT_CENTER,
            "SAVE TO",
            semibold(8.5),
            pal.faint,
        );
        let max_chars = (((rect.width() - 118.0) / 6.3).max(12.0)) as usize;
        let shown = shorten_path(Path::new(&self.cfg.download_dir), max_chars);
        text::paint_text(
            p,
            egui::pos2(rect.left() + 39.0, rect.center().y + 6.5),
            Align2::LEFT_CENTER,
            &shown,
            semibold(12.0),
            pal.text,
        );
        p.text(
            egui::pos2(rect.right() - 12.0, rect.center().y),
            Align2::RIGHT_CENTER,
            "Change",
            semibold(12.0),
            mix(pal.accent, Color32::WHITE, 0.3),
        );
        if resp.clicked() {
            self.picker.open_at(PickerTarget::Destination, &self.cfg.download_dir);
        }
        resp.on_hover_text("Click to choose another folder");
    }

    // ───────────────────────────── Sidebar: download button ─────────────────────────────

    pub(crate) fn ui_download_button(&mut self, ui: &mut Ui, ctx: &Context) {
        let urls = extract_urls(&self.url_input);
        let waiting = urls.len() == 1
            && self.pending_download
            && matches!(self.analysis, Analysis::Loading { .. });
        let enabled = !urls.is_empty() && !waiting;
        let audio = self.cfg.preset.is_audio();
        let label = if waiting {
            "Reading link…".to_string()
        } else if urls.len() > 1 {
            format!("Download {} links", urls.len())
        } else if let Analysis::Ready { info, .. } = &self.analysis {
            if info.is_playlist() && self.cfg.playlist {
                format!("Download playlist ({})", info.entries.unwrap_or(0))
            } else if audio {
                "Download audio".to_string()
            } else {
                "Download video".to_string()
            }
        } else if audio {
            "Download audio".to_string()
        } else {
            "Download".to_string()
        };
        let resp = button(ui, &label, Some(Icon::Download), BtnKind::Primary, 46.0, enabled);
        if resp.clicked() {
            self.start_download(ctx);
        }
    }

    // ───────────────────────────── Queue ─────────────────────────────

    pub(crate) fn ui_queue(&mut self, ui: &mut Ui, ctx: &Context) {
        let pal = self.pal;
        let time = self.time;
        let total = self.jobs.len();
        let active = self.jobs.iter().filter(|j| j.is_active()).count();
        let done = self.jobs.iter().filter(|j| j.state == JobState::Done).count();
        let failed = self
            .jobs
            .iter()
            .filter(|j| matches!(j.state, JobState::Failed(_) | JobState::Cancelled))
            .count();

        let mut clear_finished = false;
        let mut new_concurrency: Option<usize> = None;

        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            ui.label(RichText::new("Downloads").font(theme::bold(19.0)).color(pal.text));
            if active > 0 {
                ui.add_space(2.0);
                widgets::pill(
                    ui,
                    &format!("{active} active"),
                    mix(pal.accent, Color32::WHITE, 0.5),
                    alpha(pal.accent, 46),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(20.0);
                let finished = done + failed;
                if finished > 0 {
                    if button_sized(
                        ui,
                        "Clear finished",
                        Some(Icon::Trash),
                        BtnKind::Ghost,
                        Vec2::new(132.0, 30.0),
                        true,
                    )
                    .on_hover_text("Remove completed, failed and cancelled items from the list")
                    .clicked()
                    {
                        clear_finished = true;
                    }
                    ui.add_space(6.0);
                }
                let mut c = self.cfg.concurrency;
                if stepper_rtl(ui, &pal, &mut c, 1, 8) {
                    new_concurrency = Some(c);
                }
                ui.add_space(2.0);
                ui.label(RichText::new("Parallel").size(12.0).color(pal.faint));
            });
        });
        ui.add_space(8.0);

        // Filter tabs + aggregate speed
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            ui.spacing_mut().item_spacing.x = 6.0;
            let tabs = [
                (Filter::All, "All", total),
                (Filter::Active, "Active", active),
                (Filter::Done, "Done", done),
                (Filter::Failed, "Failed", failed),
            ];
            for (f, label, count) in tabs {
                if chip(ui, &format!("{label} {count}"), self.filter == f, 28.0).clicked() {
                    self.filter = f;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(20.0);
                let sp = self.total_speed();
                if sp > 0.0 {
                    text::label_line(
                        ui,
                        &format!("Total {}", fmt_speed(sp)),
                        semibold(12.0),
                        mix(pal.accent, Color32::WHITE, 0.35),
                    );
                }
            });
        });
        ui.add_space(10.0);

        let filter = self.filter;
        let mut actions: Vec<(u64, JobAction)> = Vec::new();
        let mut show_all = false;

        ScrollArea::vertical()
            .id_salt("td-queue-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                Frame::none()
                    .inner_margin(Margin::symmetric(20.0, 0.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let mut any = false;
                        for job in self.jobs.iter_mut().filter(|j| j.matches(filter)) {
                            any = true;
                            if let Some(a) = job_card(ui, job, &pal, time) {
                                actions.push((job.id, a));
                            }
                            ui.add_space(10.0);
                        }
                        if !any {
                            if total == 0 {
                                empty_state(ui, &pal);
                            } else {
                                ui.add_space(36.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new("Nothing matches this filter")
                                            .font(semibold(14.0))
                                            .color(pal.muted),
                                    );
                                    ui.add_space(8.0);
                                    if button_sized(ui, "Show all", None, BtnKind::Secondary, Vec2::new(96.0, 30.0), true).clicked() {
                                        show_all = true;
                                    }
                                });
                            }
                        }
                        ui.add_space(16.0);
                    });
            });

        if show_all {
            self.filter = Filter::All;
        }
        if clear_finished {
            self.jobs.retain(|j| j.is_active());
        }
        if let Some(c) = new_concurrency {
            self.cfg.concurrency = c.clamp(1, 8);
            self.cfg.save();
            self.engine.set_concurrency(self.cfg.concurrency);
        }
        for (id, a) in actions {
            match a {
                JobAction::Pause => self.pause_job(id),
                JobAction::Resume => self.resume_job(id, ctx),
                JobAction::Cancel => self.cancel_job(id),
                JobAction::Retry => self.retry_job(id, ctx),
                JobAction::Remove => self.remove_job(id),
                JobAction::OpenFolder => {
                    let job = self.jobs.iter().find(|j| j.id == id);
                    if let Some(pl) = job.and_then(|j| j.playlist.as_ref()) {
                        let dir = pl.folder_path.clone();
                        self.open_dir(&dir);
                    } else {
                        let file = job.and_then(|j| j.file.clone());
                        self.open_folder(file.as_deref());
                    }
                }
            }
        }
    }

    // ───────────────────────────── Settings modal ─────────────────────────────

    pub(crate) fn ui_settings(&mut self, ctx: &Context) {
        let pal = self.pal;
        let screen = ctx.screen_rect();

        let backdrop = egui::Area::new(Id::new("td-settings-backdrop"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min);
        let clicked_out = backdrop
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
                ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(150));
                resp.clicked()
            })
            .inner;
        if clicked_out || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_settings = false;
            return;
        }

        let frame = Frame::none()
            .fill(pal.panel)
            .stroke(Stroke::new(1.0_f32, pal.border))
            .rounding(Rounding::same(16.0))
            .inner_margin(Margin::same(20.0))
            .shadow(ctx.style().visuals.window_shadow);

        let max_scroll = (screen.height() - 250.0).max(220.0);

        egui::Window::new("td-settings")
            .title_bar(false)
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(600.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                    Icon::Sliders.paint(ui.painter(), r, pal.accent, 1.0);
                    ui.add_space(2.0);
                    ui.label(RichText::new("Settings").font(theme::bold(17.0)).color(pal.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, Icon::Close, BtnKind::Ghost, Vec2::new(28.0, 28.0), true)
                            .on_hover_text("Close")
                            .clicked()
                        {
                            self.show_settings = false;
                        }
                    });
                });
                ui.add_space(6.0);

                ScrollArea::vertical()
                    .id_salt("td-settings-scroll")
                    .max_height(max_scroll)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width() - 6.0);
                        self.ui_settings_body(ui, ctx);
                    });

                ui.add_space(10.0);
                widgets::divider(ui);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if button_sized(ui, "Reset to defaults", None, BtnKind::Ghost, Vec2::new(140.0, 34.0), true).clicked() {
                        let d = crate::config::Config::default();
                        // keep tool paths & folder? no: full reset except accent stays as chosen
                        self.settings_draft = d;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button_sized(ui, "Save settings", Some(Icon::Check), BtnKind::Primary, Vec2::new(142.0, 34.0), true).clicked() {
                            self.save_settings(ctx);
                        }
                        if button_sized(ui, "Cancel", None, BtnKind::Secondary, Vec2::new(86.0, 34.0), true).clicked() {
                            self.show_settings = false;
                        }
                    });
                });
            });
    }

    fn ui_settings_body(&mut self, ui: &mut Ui, ctx: &Context) {
        let pal = self.pal;

        // ── Downloads
        settings_section(ui, &pal, "Downloads");
        field(ui, &pal, "Save videos to", "/home/you/Videos", &mut self.settings_draft.download_dir);
        ui.add_space(4.0);
        if button_sized(ui, "Browse folders…", Some(Icon::Folder), BtnKind::Secondary, Vec2::new(152.0, 30.0), true).clicked() {
            let dir = self.settings_draft.download_dir.clone();
            self.picker.open_at(PickerTarget::SettingsDir, &dir);
        }
        ui.add_space(8.0);
        field(ui, &pal, "Filename template", "%(title)s [%(id)s].%(ext)s", &mut self.settings_draft.filename_template);
        ui.add_space(2.0);
        ui.label(
            RichText::new("yt-dlp output template. %(title)s, %(id)s, %(uploader)s, %(ext)s are available. Playlists are saved inside a folder named after the playlist.")
                .size(11.0)
                .color(pal.faint),
        );
        ui.add_space(10.0);
        ui.label(RichText::new("Default quality").size(12.0).color(pal.muted));
        let gap = 6.0;
        let avail = ui.available_width();
        let cw = ((avail - gap * 2.0) / 3.0).floor();
        for row in Preset::ALL.chunks(3) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for p in row {
                    if chip_sized(ui, p.label(), self.settings_draft.preset == *p, Vec2::new(cw, 32.0), true).clicked() {
                        self.settings_draft.preset = *p;
                    }
                }
            });
        }
        if self.settings_draft.preset == Preset::Custom {
            ui.add_space(4.0);
            field(ui, &pal, "", "Format selector, e.g. bv*[height<=1080]+ba/b", &mut self.settings_draft.custom_format);
        }
        if !self.settings_draft.preset.is_audio() && self.settings_draft.preset != Preset::Custom {
            ui.add_space(6.0);
            ui.label(RichText::new("Container").size(12.0).color(pal.muted));
            let cw4 = ((avail - gap * 3.0) / 4.0).floor();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for c in Container::ALL {
                    if chip_sized(ui, c.label(), self.settings_draft.container == c, Vec2::new(cw4, 30.0), true).clicked() {
                        self.settings_draft.container = c;
                    }
                }
            });
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Parallel downloads").size(13.0).color(pal.text));
            ui.label(RichText::new("how many at once").size(11.5).color(pal.faint));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut c = self.settings_draft.concurrency;
                if stepper_rtl(ui, &pal, &mut c, 1, 8) {
                    self.settings_draft.concurrency = c;
                }
            });
        });

        // ── Behaviour
        ui.add_space(6.0);
        settings_section(ui, &pal, "Behaviour");
        toggle_row(ui, "Download playlists", "When a link belongs to a playlist, fetch all of it", &mut self.settings_draft.playlist);
        if self.settings_draft.playlist {
            toggle_row_inner(
                ui,
                "Number videos in playlist order",
                "Save as 001 - Title, 002 - Title… in one folder",
                &mut self.settings_draft.number_playlist,
            );
        }
        toggle_row(ui, "Embed subtitles", "Attach English subtitles to videos", &mut self.settings_draft.subtitles);
        if self.settings_draft.subtitles {
            toggle_row_inner(ui, "Auto-generated", "Include YouTube's automatic captions", &mut self.settings_draft.auto_subs);
        }
        toggle_row(ui, "Skip sponsor segments", "Remove SponsorBlock-marked segments (needs ffmpeg)", &mut self.settings_draft.sponsorblock);
        toggle_row(ui, "Embed thumbnail", "Use the video still as cover art", &mut self.settings_draft.embed_thumb);
        toggle_row(ui, "Embed metadata", "Title, artist, description and chapters", &mut self.settings_draft.embed_meta);

        // ── Network & access
        ui.add_space(6.0);
        settings_section(ui, &pal, "Network & access");
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Cookies from browser").size(12.0).color(pal.muted));
                ui.add_space(2.0);
                egui::ComboBox::from_id_salt("td-cookies")
                    .selected_text(browser_label(&self.settings_draft.cookie_browser))
                    .width(220.0)
                    .show_ui(ui, |ui| {
                        for (v, l) in BROWSERS {
                            ui.selectable_value(&mut self.settings_draft.cookie_browser, v.to_string(), l);
                        }
                    });
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.label(RichText::new("Speed limit").size(12.0).color(pal.muted));
                ui.add_space(2.0);
                field(ui, &pal, "", "unlimited (e.g. 5M)", &mut self.settings_draft.rate_limit);
            });
        });
        ui.add_space(2.0);
        ui.label(
            RichText::new("Cookies unlock private, age-restricted and “confirm you're not a bot” videos.")
                .size(11.0)
                .color(pal.faint),
        );
        ui.add_space(8.0);
        field(ui, &pal, "Proxy", "e.g. socks5://127.0.0.1:1080 or http://host:port", &mut self.settings_draft.proxy);

        // ── Tools
        ui.add_space(6.0);
        settings_section(ui, &pal, "Tools");
        field(ui, &pal, "yt-dlp executable", "yt-dlp", &mut self.settings_draft.ytdlp_path);
        ui.add_space(6.0);
        field(ui, &pal, "ffmpeg executable", "ffmpeg", &mut self.settings_draft.ffmpeg_path);
        ui.add_space(8.0);
        // Detected versions
        let status_rows = [
            match &self.deps.ytdlp_version {
                Some(v) => (true, format!("yt-dlp {v}")),
                None => (false, format!("yt-dlp not found at “{}”", self.settings_draft.ytdlp_path)),
            },
            match &self.deps.ffmpeg_version {
                Some(v) => (true, format!("ffmpeg {v}")),
                None => (false, format!("ffmpeg not found at “{}”", self.settings_draft.ffmpeg_path)),
            },
            match &self.deps.js_runtime {
                Some(v) => (true, format!("JavaScript runtime: {v}")),
                None => (false, "No supported JavaScript runtime — install Deno 2.3+".to_string()),
            },
        ];
        for (ok, text) in status_rows {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                if ok { Icon::Check.paint(ui.painter(), r, pal.ok, 1.05); } else { Icon::Alert.paint(ui.painter(), r, pal.err, 1.0); }
                text::label_wrapped(
                    ui,
                    &text,
                    FontId::proportional(12.0),
                    if ok { pal.muted } else { pal.err },
                );
            });
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let ytdlp = TubeDock::bin(&self.settings_draft.ytdlp_path, "yt-dlp");
            let ffmpeg = TubeDock::bin(&self.settings_draft.ffmpeg_path, "ffmpeg");
            if button_sized(ui, "Re-check", Some(Icon::Refresh), BtnKind::Secondary, Vec2::new(104.0, 30.0), true).clicked() {
                engine::spawn_deps(self.engine.evt_tx.clone(), ytdlp.clone(), ffmpeg.clone());
            }
            let upd_label = if self.update_running { "Updating…" } else { "Update yt-dlp" };
            if button_sized(ui, upd_label, Some(Icon::Download), BtnKind::Secondary, Vec2::new(132.0, 30.0), !self.update_running).clicked() {
                self.update_running = true;
                engine::spawn_update(self.engine.evt_tx.clone(), ytdlp.clone());
                self.toast("Running yt-dlp -U…", ToastKind::Info);
            }
        });
        if !matches!(self.deps.ytdlp_version, Some(_)) {
            ui.add_space(4.0);
            ui.label(
                RichText::new("Install yt-dlp with your package manager or pip, or point the field above at the binary.")
                    .size(11.0)
                    .color(pal.faint),
            );
        }
        if self.deps.js_runtime.is_none() {
            ui.add_space(4.0);
            ui.label(
                RichText::new("YouTube needs Deno 2.3+ for yt-dlp to solve JavaScript challenges. Install Deno, then click Re-check. Node 22+ also works if you add --js-runtimes node to Extra yt-dlp arguments.")
                    .size(11.0)
                    .color(pal.faint),
            );
        }
        ui.add_space(8.0);
        field(ui, &pal, "Extra yt-dlp arguments", "--no-mtime --geo-bypass (optional)", &mut self.settings_draft.extra_args);

        // ── Appearance
        ui.add_space(6.0);
        settings_section(ui, &pal, "Appearance");
        ui.label(RichText::new("Accent colour").size(12.0).color(pal.muted));
        ui.add_space(2.0);
        accent_swatches(ui, &pal, &mut self.settings_draft.accent);
        ui.add_space(12.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new("TubeDock 0.1.0  ·  a friendly face for yt-dlp")
                    .size(11.5)
                    .color(pal.faint),
            );
            let _ = ctx;
        });
    }
}

// ───────────────────────────── Job card ─────────────────────────────

fn job_card(ui: &mut Ui, job: &mut Job, pal: &Palette, time: f64) -> Option<JobAction> {
    let mut action: Option<JobAction> = None;
    let border_col = match &job.state {
        JobState::Running => mix(pal.border, pal.accent, 0.55),
        JobState::Post(_) => mix(pal.border, pal.warn, 0.45),
        JobState::Paused => mix(pal.border, pal.warn, 0.35),
        JobState::Failed(_) => mix(pal.border, pal.err, 0.55),
        _ => pal.border,
    };
    Frame::none()
        .fill(pal.card)
        .stroke(Stroke::new(1.0_f32, border_col))
        .rounding(Rounding::same(14.0))
        .inner_margin(Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            // Top: thumbnail + title/meta + quick actions
            ui.horizontal(|ui| {
                let (trect, _) = ui.allocate_exact_size(Vec2::new(108.0, 60.0), Sense::hover());
                let has_thumb = job.thumb.is_some();
                let icon = if job.preset.is_audio() { Icon::Music } else { Icon::Play };
                thumb_image(ui, trect, job.thumb.as_ref(), pal, icon, None);
                if !has_thumb && matches!(job.state, JobState::Running | JobState::Post(_)) {
                    let p = ui.painter();
                    p.rect_filled(trect, Rounding::same(9.0), Color32::from_black_alpha(110));
                    widgets::spinner(p, trect.center(), 11.0, time, pal.accent, Color32::from_white_alpha(40));
                }
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    ui.add_space(1.0);
                    ui.horizontal(|ui| {
                        let bw = 30.0;
                        let avail = ui.available_width();
                        ui.allocate_ui_with_layout(
                            Vec2::new((avail - bw).max(50.0), 26.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                text::label_truncated(
                                    ui,
                                    &job.title,
                                    semibold(14.0),
                                    pal.text,
                                );
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            if icon_button(ui, Icon::Trash, BtnKind::Ghost, Vec2::new(28.0, 26.0), true)
                                .on_hover_text("Remove from list")
                                .clicked()
                            {
                                action = Some(JobAction::Remove);
                            }
                            match &job.state {
                                JobState::Done => {
                                    if icon_button(ui, Icon::Folder, BtnKind::Ghost, Vec2::new(28.0, 26.0), true)
                                        .on_hover_text("Open downloads folder")
                                        .clicked()
                                    {
                                        action = Some(JobAction::OpenFolder);
                                    }
                                    let pl_failed = job
                                        .playlist
                                        .as_ref()
                                        .map(|pl| pl.failed())
                                        .unwrap_or(0);
                                    if pl_failed > 0
                                        && icon_button(ui, Icon::Refresh, BtnKind::Ghost, Vec2::new(28.0, 26.0), true)
                                            .on_hover_text("Retry failed videos (saved ones are kept)")
                                            .clicked()
                                    {
                                        action = Some(JobAction::Retry);
                                    }
                                }
                                JobState::Failed(_) | JobState::Cancelled => {
                                    if icon_button(ui, Icon::Refresh, BtnKind::Ghost, Vec2::new(28.0, 26.0), true)
                                        .on_hover_text("Retry")
                                        .clicked()
                                    {
                                        action = Some(JobAction::Retry);
                                    }
                                }
                                JobState::Paused => {
                                    if icon_button(ui, Icon::Close, BtnKind::Ghost, Vec2::new(28.0, 26.0), true)
                                        .on_hover_text("Cancel paused download")
                                        .clicked()
                                    {
                                        action = Some(JobAction::Cancel);
                                    }
                                    if icon_button(ui, Icon::Play, BtnKind::Ghost, Vec2::new(28.0, 26.0), true)
                                        .on_hover_text("Resume download")
                                        .clicked()
                                    {
                                        action = Some(JobAction::Resume);
                                    }
                                }
                                _ => {
                                    if icon_button(ui, Icon::Close, BtnKind::Ghost, Vec2::new(28.0, 26.0), true)
                                        .on_hover_text("Cancel download")
                                        .clicked()
                                    {
                                        action = Some(JobAction::Cancel);
                                    }
                                    let can_pause = matches!(
                                        job.state,
                                        JobState::Queued | JobState::Running
                                    ) && !job.pausing;
                                    let pause = icon_button(
                                        ui,
                                        Icon::Pause,
                                        BtnKind::Ghost,
                                        Vec2::new(28.0, 26.0),
                                        can_pause,
                                    );
                                    let pause = if job.pausing {
                                        pause.on_hover_text("Pausing…")
                                    } else if matches!(job.state, JobState::Post(_)) {
                                        pause.on_hover_text("Cannot pause while processing")
                                    } else {
                                        pause.on_hover_text("Pause download")
                                    };
                                    if pause.clicked() {
                                        action = Some(JobAction::Pause);
                                    }
                                }
                            }
                        });
                    });
                    let sub = match (&job.playlist, &job.channel) {
                        (Some(pl), Some(c)) if !c.is_empty() => format!(
                            "Playlist  ·  {} {}  ·  {}",
                            pl.total,
                            if pl.total == 1 { "video" } else { "videos" },
                            truncate(c, 26)
                        ),
                        (Some(pl), _) => format!(
                            "Playlist  ·  {} {}  ·  {}/",
                            pl.total,
                            if pl.total == 1 { "video" } else { "videos" },
                            truncate(&pl.folder, 30)
                        ),
                        (None, Some(c)) if !c.is_empty() => {
                            format!("{}  ·  {}", truncate(c, 26), job.summary())
                        }
                        (None, _) => job.summary(),
                    };
                    text::label_truncated(
                        ui,
                        &sub,
                        FontId::proportional(11.5),
                        pal.muted,
                    );
                });
            });

            ui.add_space(9.0);

            // Progress bar
            let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 8.0), Sense::hover());
            match &job.state {
                JobState::Running if job.progress <= 0.001 => {
                    widgets::indeterminate_bar(ui.painter(), bar, pal, time)
                }
                JobState::Running => widgets::progress_bar(ui.painter(), bar, job.progress, pal, true, time),
                JobState::Post(_) => widgets::indeterminate_bar(ui.painter(), bar, pal, time),
                JobState::Paused => widgets::progress_bar(ui.painter(), bar, job.progress, pal, false, time),
                JobState::Done => widgets::progress_bar(ui.painter(), bar, 1.0, pal, false, time),
                JobState::Failed(_) => {
                    let err_pal = Palette {
                        accent: pal.err,
                        accent2: mix(pal.err, pal.warn, 0.35),
                        ..*pal
                    };
                    widgets::progress_bar(ui.painter(), bar, job.progress.max(0.03), &err_pal, false, time);
                }
                JobState::Queued | JobState::Cancelled => {
                    let p = ui.painter();
                    p.rect_filled(bar, Rounding::same(4.0), pal.input);
                    p.rect_stroke(bar.shrink(0.5), Rounding::same(4.0), Stroke::new(1.0_f32, alpha(pal.border, 170)));
                }
            }
            ui.add_space(7.0);

            // Status row
            match &job.state {
                JobState::Queued => {
                    ui.horizontal(|ui| {
                        let qmsg = if job.pausing {
                            "Pausing…".to_string()
                        } else {
                            match &job.playlist {
                                Some(pl) => format!("Waiting for a free slot…  {} videos", pl.total),
                                None => "Waiting for a free slot…".to_string(),
                            }
                        };
                        text::label_line(
                            ui,
                            &qmsg,
                            FontId::proportional(12.0),
                            pal.muted,
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if job.pausing {
                                widgets::pill(ui, "PAUSING", pal.warn, alpha(pal.warn, 30));
                            } else {
                                widgets::pill(ui, "QUEUED", pal.muted, alpha(pal.muted, 26));
                            }
                        });
                    });
                }
                JobState::Running => {
                    let pl_status = job.playlist.as_ref().map(|pl| {
                        (
                            pl.done(),
                            pl.failed(),
                            pl.total,
                            pl.current,
                            pl.current_title().map(str::to_string),
                        )
                    });
                    ui.horizontal(|ui| {
                        let label = if job.pausing {
                            "Pausing…".to_string()
                        } else {
                            match &pl_status {
                                Some((_, _, total, Some(cur), _)) => {
                                    format!("Downloading {} of {total}", cur)
                                }
                                Some((done, failed, total, None, _)) => {
                                    let finished = done + failed;
                                    if finished >= *total && *total > 0 {
                                        format!("Finishing {total} videos")
                                    } else {
                                        format!("Preparing next video… {} of {total}", (finished + 1).min(*total))
                                    }
                                }
                                None => "Downloading".to_string(),
                            }
                        };
                        text::label_line(
                            ui,
                            &label,
                            semibold(12.0),
                            mix(pal.accent, Color32::WHITE, 0.3),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if job.eta > 0.0 {
                                text::label_line(
                                    ui,
                                    &format!("ETA {}", fmt_duration(job.eta)),
                                    FontId::proportional(11.5),
                                    pal.muted,
                                );
                            }
                            if job.speed > 0.0 {
                                text::label_line(
                                    ui,
                                    &format!("·  {}", fmt_speed(job.speed)),
                                    FontId::proportional(11.5),
                                    pal.muted,
                                );
                            }
                            if job.total > 0.0 {
                                text::label_line(
                                    ui,
                                    &format!("·  {}", fmt_bytes(job.total)),
                                    FontId::proportional(11.5),
                                    pal.faint,
                                );
                            }
                            text::label_line(
                                ui,
                                &format!("{:.0}%", job.progress * 100.0),
                                semibold(13.0),
                                pal.text,
                            );
                        });
                    });
                    if let Some((done, failed, _total, _, Some(cur_title))) = &pl_status {
                        ui.add_space(2.0);
                        let detail = format!(
                            "{}  ·  {done} saved{}  ·  {}",
                            truncate(cur_title, 80),
                            if *failed > 0 { format!(" · {failed} failed") } else { String::new() },
                            job.summary()
                        );
                        text::label_truncated(
                            ui,
                            &detail,
                            FontId::proportional(11.0),
                            pal.muted,
                        );
                    }
                }
                JobState::Post(text) => {
                    let text = text.clone();
                    ui.horizontal(|ui| {
                        text::label_line(
                            ui,
                            &text,
                            semibold(12.0),
                            mix(pal.warn, Color32::WHITE, 0.25),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            widgets::pill(ui, "PROCESSING", mix(pal.warn, Color32::WHITE, 0.2), alpha(pal.warn, 34));
                        });
                    });
                }
                JobState::Paused => {
                    let msg = match &job.playlist {
                        Some(pl) => {
                            let done = pl.done();
                            let failed = pl.failed();
                            if done + failed > 0 {
                                format!(
                                    "Paused  ·  {done} of {} saved{}",
                                    pl.total,
                                    if failed > 0 { format!("  ·  {failed} failed") } else { String::new() }
                                )
                            } else {
                                format!(
                                    "Paused  ·  {} {} waiting",
                                    pl.total,
                                    if pl.total == 1 { "video" } else { "videos" }
                                )
                            }
                        }
                        None => "Paused  ·  resume when ready".to_string(),
                    };
                    ui.horizontal(|ui| {
                        text::label_line(
                            ui,
                            &msg,
                            FontId::proportional(12.0),
                            mix(pal.warn, Color32::WHITE, 0.25),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            widgets::pill(ui, "PAUSED", mix(pal.warn, Color32::WHITE, 0.2), alpha(pal.warn, 34));
                        });
                    });
                }
                JobState::Done => {
                    let pl_done = job.playlist.as_ref().map(|pl| (pl.done(), pl.failed(), pl.total, pl.folder.clone()));
                    let saved_text = match &pl_done {
                        Some((done, failed, total, folder)) => {
                            if *failed > 0 {
                                format!("Playlist saved  ·  {done} of {total} in {folder}/  ·  {failed} failed")
                            } else {
                                format!("Saved  ·  {done} {}  ·  {folder}/", if *done == 1 { "video" } else { "videos" })
                            }
                        }
                        None => match job.file.as_deref() {
                            Some(f) => {
                                let name = Path::new(f)
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_else(|| f.to_string());
                                format!("Saved  ·  {name}")
                            }
                            None => "Saved to disk".to_string(),
                        },
                    };
                    let any_failed = pl_done.as_ref().map(|(_, f, _, _)| *f > 0).unwrap_or(false);
                    let text_col = if any_failed {
                        mix(pal.warn, Color32::WHITE, 0.25)
                    } else {
                        mix(pal.ok, Color32::WHITE, 0.25)
                    };
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                        Icon::Check.paint(ui.painter(), r, if any_failed { pal.warn } else { pal.ok }, 1.1);
                        ui.add_space(1.0);
                        text::label_truncated(
                            ui,
                            &saved_text,
                            FontId::proportional(12.0),
                            text_col,
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if let Some((_, failed, _, _)) = &pl_done {
                                if *failed > 0 {
                                    widgets::pill(ui, &format!("{failed} FAILED"), pal.err, alpha(pal.err, 34));
                                }
                            } else if job.total > 0.0 {
                                ui.label(RichText::new(fmt_bytes(job.total)).size(11.5).color(pal.muted));
                            }
                        });
                    });
                }
                JobState::Failed(msg) => {
                    let msg = msg.clone();
                    ui.horizontal(|ui| {
                        let short_msg = truncate(&msg, 120);
                        text::label_line(
                            ui,
                            &short_msg,
                            FontId::proportional(12.0),
                            mix(pal.err, Color32::WHITE, 0.3),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            widgets::pill(ui, "FAILED", pal.err, alpha(pal.err, 34));
                        });
                    });
                }
                JobState::Cancelled => {
                    ui.horizontal(|ui| {
                        text::label_line(ui, "Cancelled", FontId::proportional(12.0), pal.faint);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            widgets::pill(ui, "CANCELLED", pal.faint, alpha(pal.faint, 26));
                        });
                    });
                }
            }

            // Playlist items + log toggles and panels
            let has_items = job
                .playlist
                .as_ref()
                .map(|pl| !pl.items.is_empty())
                .unwrap_or(false);
            let has_log = !job.log.is_empty() && !matches!(job.state, JobState::Post(_));
            if has_items || has_log {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if has_items {
                        let label = if job.show_items { "Hide playlist" } else { "Show playlist" };
                        let icon = if job.show_items { Icon::ChevronUp } else { Icon::ChevronDown };
                        if button_sized(ui, label, Some(icon), BtnKind::Ghost, Vec2::new(126.0, 24.0), true).clicked() {
                            job.show_items = !job.show_items;
                        }
                    }
                    if has_log {
                        let label = if job.show_log { "Hide log" } else { "Show log" };
                        let icon = if job.show_log { Icon::ChevronUp } else { Icon::ChevronDown };
                        if button_sized(ui, label, Some(icon), BtnKind::Ghost, Vec2::new(104.0, 24.0), true).clicked() {
                            job.show_log = !job.show_log;
                        }
                    }
                });
                if has_items && job.show_items {
                    if let Some(pl) = job.playlist.as_ref() {
                        ui.add_space(2.0);
                        playlist_items_panel(ui, job.id, pl, pal, time);
                    }
                }
                if has_log && job.show_log {
                    ui.add_space(2.0);
                    Frame::none()
                        .fill(pal.input)
                        .stroke(Stroke::new(1.0_f32, alpha(pal.border, 160)))
                        .rounding(Rounding::same(9.0))
                        .inner_margin(Margin::symmetric(10.0, 8.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ScrollArea::vertical()
                                .id_salt(("td-job-log", job.id))
                                .max_height(140.0)
                                .auto_shrink([false, false])
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    for line in &job.log {
                                        text::label_wrapped(
                                            ui,
                                            line,
                                            FontId::monospace(11.0),
                                            pal.muted,
                                        );
                                    }
                                });
                        });
                }
            }
        });
    action
}

/// Expandable per-video checklist for a playlist job: original playlist
/// order, with pending/running/done/failed state and the failure reason.
fn playlist_items_panel(ui: &mut Ui, job_id: u64, pl: &PlaylistJob, pal: &Palette, time: f64) {
    Frame::none()
        .fill(pal.input)
        .stroke(Stroke::new(1.0_f32, alpha(pal.border, 160)))
        .rounding(Rounding::same(9.0))
        .inner_margin(Margin::symmetric(10.0, 8.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let summary = format!(
                    "{}  ·  {} saved  ·  {} failed  ·  {} total",
                    pl.folder,
                    pl.done(),
                    pl.failed(),
                    pl.total
                );
                text::label_truncated(
                    ui,
                    &summary,
                    FontId::proportional(11.0),
                    pal.muted,
                );
            });
            ui.add_space(3.0);
            ScrollArea::vertical()
                .id_salt(("td-job-items", job_id))
                .max_height(190.0)
                .auto_shrink([false, false])
                .stick_to_bottom(false)
                .show(ui, |ui| {
                    for it in &pl.items {
                        let (status_text, status_col, title_col) = match &it.status {
                            ItemStatus::Pending => ("waiting".to_string(), pal.faint, pal.muted),
                            ItemStatus::Running => ("downloading…".to_string(), mix(pal.accent, Color32::WHITE, 0.3), pal.text),
                            ItemStatus::Done { already: true } => ("already saved".to_string(), pal.faint, pal.muted),
                            ItemStatus::Done { already: false } => ("saved".to_string(), pal.ok, pal.text),
                            ItemStatus::Failed(_) => ("failed".to_string(), pal.err, pal.muted),
                        };
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let (ir, _) = ui.allocate_exact_size(Vec2::new(26.0, 18.0), Sense::hover());
                            text::paint_text(
                                ui.painter(),
                                ir.right_center(),
                                Align2::RIGHT_CENTER,
                                &format!("{:03}", it.index),
                                FontId::monospace(10.5),
                                pal.faint,
                            );
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                            match &it.status {
                                ItemStatus::Done { .. } => Icon::Check.paint(ui.painter(), r, pal.ok, 1.0),
                                ItemStatus::Failed(_) => Icon::Close.paint(ui.painter(), r, pal.err, 1.0),
                                ItemStatus::Running => {
                                    widgets::spinner(ui.painter(), r.center(), 5.5, time, pal.accent, alpha(pal.accent, 40))
                                }
                                ItemStatus::Pending => {
                                    ui.painter().circle_stroke(
                                        r.center(),
                                        3.8,
                                        Stroke::new(1.2_f32, alpha(pal.faint, 180)),
                                    );
                                }
                            }
                            let avail = ui.available_width();
                            let sw = 86.0;
                            ui.allocate_ui_with_layout(
                                Vec2::new((avail - sw).max(60.0), 18.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    text::label_truncated(
                                        ui,
                                        &it.title,
                                        FontId::proportional(12.0),
                                        title_col,
                                    );
                                },
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                text::label_line(
                                    ui,
                                    &status_text,
                                    FontId::proportional(10.5),
                                    status_col,
                                );
                            });
                        });
                        if let ItemStatus::Failed(msg) = &it.status {
                            ui.horizontal(|ui| {
                                ui.add_space(50.0);
                                text::label_wrapped(
                                    ui,
                                    msg,
                                    FontId::proportional(11.0),
                                    mix(pal.err, Color32::WHITE, 0.15),
                                );
                            });
                        }
                    }
                });
        });
}

fn empty_state(ui: &mut Ui, pal: &Palette) {
    ui.add_space(48.0);
    let avail = ui.available_width();
    let w = avail.min(460.0);
    ui.vertical_centered(|ui| {
        Frame::none()
            .fill(alpha(pal.card, 140))
            .stroke(Stroke::new(1.0_f32, alpha(pal.border, 200)))
            .rounding(Rounding::same(18.0))
            .inner_margin(Margin::symmetric(28.0, 30.0))
            .show(ui, |ui| {
                ui.set_width(w - 56.0);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                // soft accent disc
                let p = ui.painter();
                let c = r.center();
                gradient_round_rect(p, egui::Rect::from_center_size(c, Vec2::splat(58.0)), 29.0, alpha(pal.accent, 60), alpha(pal.accent2, 60));
                Icon::Download.paint(p, egui::Rect::from_center_size(c, Vec2::splat(40.0)), mix(pal.accent, Color32::WHITE, 0.45), 1.0);
                ui.add_space(10.0);
                ui.label(RichText::new("Nothing in the queue yet").font(theme::bold(16.5)).color(pal.text));
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Paste a link on the left, pick a quality, and hit Download.")
                        .size(13.0)
                        .color(pal.muted),
                );
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add_space((ui.available_width() - 318.0).max(0.0) / 2.0);
                        let steps = [("1", "Paste link"), ("2", "Choose quality"), ("3", "Download")];
                        for (i, (n, t)) in steps.iter().enumerate() {
                            if i > 0 {
                                ui.add_space(2.0);
                                let (a, _) = ui.allocate_exact_size(Vec2::new(14.0, 20.0), Sense::hover());
                                Icon::ArrowRight.paint(ui.painter(), a, pal.faint, 0.9);
                                ui.add_space(2.0);
                            }
                            let (cr, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                            ui.painter().circle_filled(cr.center(), 10.0, alpha(pal.accent, 46));
                            ui.painter().text(cr.center(), Align2::CENTER_CENTER, *n, semibold(11.0), mix(pal.accent, Color32::WHITE, 0.5));
                            ui.add_space(2.0);
                            ui.label(RichText::new(*t).size(12.0).color(pal.muted));
                        }
                    });
                });
            });
    });
}

// ───────────────────────────── Shared widgets ─────────────────────────────

/// Card container with the app's standard look.
pub fn card_frame<R>(ui: &mut Ui, pal: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::none()
        .fill(pal.card)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .rounding(Rounding::same(14.0))
        .inner_margin(Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A compact toggle row used inside cards (no hover bleed).
pub fn toggle_row_inner(ui: &mut Ui, title: &str, subtitle: &str, value: &mut bool) -> bool {
    ui.scope(|ui| {
        ui.add_space(-2.0);
        let changed = toggle_row(ui, title, subtitle, value);
        changed
    })
    .inner
}

/// Text field with label, styled like the URL box.
pub fn field(ui: &mut Ui, pal: &Palette, label: &str, hint: &str, value: &mut String) -> Response {
    if !label.is_empty() {
        ui.label(RichText::new(label).size(12.0).color(pal.muted));
        ui.add_space(-2.0);
    }
    let resp = Frame::none()
        .fill(pal.input)
        .rounding(Rounding::same(9.0))
        .stroke(Stroke::new(1.0_f32, pal.border))
        .inner_margin(Margin::symmetric(10.0, 8.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::TextEdit::singleline(value)
                    .frame(false)
                    .hint_text(hint)
                    .desired_width(f32::INFINITY)
                    .font(FontId::proportional(13.0)),
            )
        })
        .inner;
    resp
}

/// Same stepper, laid out for a parent that uses a right-to-left layout
/// (children are added in reverse so they render − n +).
pub fn stepper_rtl(ui: &mut Ui, pal: &Palette, value: &mut usize, min: usize, max: usize) -> bool {
    let mut changed = false;
    ui.spacing_mut().item_spacing.x = 2.0;
    if icon_button(ui, Icon::Plus, BtnKind::Secondary, Vec2::new(26.0, 26.0), *value < max).clicked() {
        *value = (*value + 1).min(max);
        changed = true;
    }
    let (r, _) = ui.allocate_exact_size(Vec2::new(22.0, 26.0), Sense::hover());
    ui.painter()
        .text(r.center(), Align2::CENTER_CENTER, value.to_string(), semibold(13.0), pal.text);
    if icon_button(ui, Icon::Minus, BtnKind::Secondary, Vec2::new(26.0, 26.0), *value > min).clicked() {
        *value = value.saturating_sub(1).max(min);
        changed = true;
    }
    changed
}

pub fn settings_section(ui: &mut Ui, pal: &Palette, title: &str) {
    ui.add_space(12.0);
    ui.label(RichText::new(title.to_uppercase()).font(semibold(10.5)).color(pal.accent));
    ui.add_space(4.0);
    widgets::divider(ui);
    ui.add_space(8.0);
}

pub fn accent_swatches(ui: &mut Ui, pal: &Palette, selected: &mut usize) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        for (i, (name, a, b)) in ACCENTS.iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(36.0, 36.0), Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            let c1 = Color32::from_rgb(a[0], a[1], a[2]);
            let c2 = Color32::from_rgb(b[0], b[1], b[2]);
            let r = rect.shrink(3.0);
            gradient_round_rect(ui.painter(), r, 15.0, c1, c2);
            if *selected == i {
                ui.painter().rect_stroke(rect.shrink(0.5), Rounding::same(17.0), Stroke::new(2.0_f32, pal.text));
                Icon::Check.paint(ui.painter(), r, Color32::WHITE, 1.25);
            } else if resp.hovered() {
                ui.painter().rect_stroke(rect.shrink(0.5), Rounding::same(17.0), Stroke::new(1.0_f32, pal.border_hi));
            }
            if resp.clicked() {
                *selected = i;
                changed = true;
            }
            resp.on_hover_text(*name);
        }
    });
    changed
}

/// Thumbnail with rounded corners, placeholder gradient and optional duration pill.
pub fn thumb_image(
    ui: &mut Ui,
    rect: egui::Rect,
    tex: Option<&egui::TextureHandle>,
    pal: &Palette,
    icon: Icon,
    pill: Option<&str>,
) {
    let radius = 9.0_f32;
    let p = ui.painter().clone();
    p.rect_filled(rect, Rounding::same(radius), mix(pal.card_hi, pal.accent, 0.08));
    if let Some(t) = tex {
        ui.put(
            rect,
            egui::Image::new((t.id(), rect.size()))
                .rounding(Rounding::same(radius))
                .fit_to_exact_size(rect.size()),
        );
    } else {
        gradient_round_rect(
            &p,
            rect,
            radius,
            mix(pal.card_hi, pal.accent, 0.30),
            mix(pal.card_hi, pal.accent2, 0.22),
        );
        let ir = egui::Rect::from_center_size(rect.center(), Vec2::splat((rect.height() * 0.42).max(16.0)));
        icon.paint(&p, ir, alpha(pal.text, 175), 1.0);
    }
    if let Some(txt) = pill {
        let g = text::layout_text(&p, txt, semibold(10.0), Color32::WHITE);
        let w = g.size().x + 12.0;
        let h = g.size().y + 5.0;
        widgets::paint_pill(
            &p,
            egui::pos2(rect.right() - w - 5.0, rect.bottom() - h - 5.0),
            txt,
            Color32::WHITE,
            Color32::from_black_alpha(185),
        );
    }
}

// ───────────────────────────── Constants ─────────────────────────────

pub const BROWSERS: [(&str, &str); 10] = [
    ("", "None"),
    ("chrome", "Chrome"),
    ("chromium", "Chromium"),
    ("brave", "Brave"),
    ("edge", "Edge"),
    ("firefox", "Firefox"),
    ("opera", "Opera"),
    ("vivaldi", "Vivaldi"),
    ("safari", "Safari"),
    ("whale", "Whale"),
];

fn browser_label(v: &str) -> &'static str {
    BROWSERS
        .iter()
        .find(|(val, _)| *val == v)
        .map(|(_, l)| *l)
        .unwrap_or("None")
}
