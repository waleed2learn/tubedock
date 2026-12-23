use crate::text;
use crate::theme::{alpha, semibold, Palette};
use crate::widgets::{self, button_sized, chip, icon_button, BtnKind, Icon};
use egui::{Align, Context, Frame, Layout, Margin, Rounding, ScrollArea, Sense, Stroke, Vec2};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PickerTarget {
    Destination,
    SettingsDir,
}

struct Entry {
    name: String,
    path: PathBuf,
}

/// Built-in egui folder picker (not a native OS dialog).
/// Folder paths and names stay logical; rendering applies display-only
/// shaping/bidi transformations without changing stored data.
pub struct FolderPicker {
    pub open: bool,
    pub target: PickerTarget,
    cwd: PathBuf,
    entries: Vec<Entry>,
    selected: Option<PathBuf>,
    error: Option<String>,
    new_folder: String,
    loaded: bool,
}

impl Default for FolderPicker {
    fn default() -> Self {
        Self {
            open: false,
            target: PickerTarget::Destination,
            cwd: PathBuf::new(),
            entries: Vec::new(),
            selected: None,
            error: None,
            new_folder: String::new(),
            loaded: false,
        }
    }
}

impl FolderPicker {
    pub fn open_at(&mut self, target: PickerTarget, start: &str) {
        self.target = target;
        let mut dir = PathBuf::from(start);
        if !dir.is_dir() {
            if let Some(home) = dirs::home_dir() {
                dir = home;
            }
        }
        self.cwd = dir;
        self.selected = None;
        self.error = None;
        self.new_folder.clear();
        self.open = true;
        self.loaded = false;
    }

    fn load(&mut self) {
        self.entries.clear();
        self.error = None;
        let rd = match std::fs::read_dir(&self.cwd) {
            Ok(r) => r,
            Err(e) => {
                self.error = Some(format!("Can't open this folder: {e}"));
                return;
            }
        };
        for ent in rd.flatten() {
            let path = ent.path();
            if path.is_dir() {
                let name = ent.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    continue;
                }
                self.entries.push(Entry { name, path });
            }
        }
        self.entries
            .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        self.loaded = true;
    }

    fn go(&mut self, dir: PathBuf) {
        if dir.is_dir() {
            self.cwd = dir;
            self.selected = None;
            self.load();
        }
    }

    /// Draws the modal. Returns the chosen folder when the user confirms.
    pub fn show(&mut self, ctx: &Context, pal: &Palette) -> Option<PathBuf> {
        if !self.open {
            return None;
        }
        if !self.loaded {
            self.load();
        }
        let screen = ctx.screen_rect();

        // Dim + input-blocking backdrop.
        let backdrop = egui::Area::new(egui::Id::new("td-picker-backdrop"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min);
        let bresp = backdrop
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
                ui.painter()
                    .rect_filled(rect, 0.0, egui::Color32::from_black_alpha(150));
                resp
            })
            .inner;
        if bresp.clicked() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open = false;
            return None;
        }

        let mut chosen: Option<PathBuf> = None;
        let frame = Frame::none()
            .fill(pal.panel)
            .stroke(Stroke::new(1.0_f32, pal.border))
            .rounding(Rounding::same(16.0))
            .inner_margin(Margin::same(18.0))
            .shadow(ctx.style().visuals.window_shadow);

        egui::Window::new("td-picker")
            .title_bar(false)
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(560.0);
                // Header
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::hover());
                    Icon::Folder.paint(ui.painter(), r, pal.accent, 1.0);
                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new("Choose download folder")
                            .font(semibold(15.5))
                            .color(pal.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, Icon::Close, BtnKind::Ghost, Vec2::new(28.0, 28.0), true)
                            .on_hover_text("Close")
                            .clicked()
                        {
                            self.open = false;
                        }
                    });
                });
                ui.add_space(8.0);

                // Current path bar
                Frame::none()
                    .fill(pal.input)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::symmetric(10.0, 8.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            if button_sized(
                                ui,
                                "",
                                Some(Icon::ChevronUp),
                                BtnKind::Ghost,
                                Vec2::new(26.0, 24.0),
                                self.cwd.parent().is_some(),
                            )
                            .on_hover_text("Parent folder")
                            .clicked()
                            {
                                if let Some(p) = self.cwd.parent() {
                                    self.go(p.to_path_buf());
                                }
                            }
                            let path_text = shorten_path(&self.cwd, 62);
                            text::label_truncated(
                                ui,
                                &path_text,
                                egui::FontId::proportional(12.5),
                                pal.text,
                            );
                        });
                    });
                ui.add_space(8.0);

                // Quick places
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let home = dirs::home_dir().unwrap_or_default();
                    let places: [(&str, PathBuf); 5] = [
                        ("Home", home.clone()),
                        ("Downloads", dirs::download_dir().unwrap_or_else(|| home.join("Downloads"))),
                        ("Videos", dirs::video_dir().unwrap_or_else(|| home.join("Videos"))),
                        ("Music", dirs::audio_dir().unwrap_or_else(|| home.join("Music"))),
                        ("Desktop", dirs::desktop_dir().unwrap_or_else(|| home.join("Desktop"))),
                    ];
                    for (name, path) in places {
                        let active = self.cwd == path;
                        if chip(ui, name, active, 26.0).clicked() {
                            self.go(path);
                        }
                    }
                });
                ui.add_space(8.0);

                // Directory list
                Frame::none()
                    .fill(pal.input)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::same(4.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ScrollArea::vertical()
                            .id_salt("td-picker-list")
                            .max_height(240.0)
                            .min_scrolled_height(240.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let mut enter: Option<PathBuf> = None;
                                if self.entries.is_empty() {
                                    ui.add_space(24.0);
                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            egui::RichText::new("No sub-folders here")
                                                .size(12.5)
                                                .color(pal.faint),
                                        );
                                    });
                                    ui.add_space(24.0);
                                }
                                for ent in &self.entries {
                                    let is_sel = self.selected.as_ref() == Some(&ent.path);
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(ui.available_width(), 32.0),
                                        Sense::click(),
                                    );
                                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if resp.double_clicked() {
                                        enter = Some(ent.path.clone());
                                    } else if resp.clicked() {
                                        self.selected = Some(ent.path.clone());
                                    }
                                    let p = ui.painter();
                                    if is_sel {
                                        p.rect_filled(rect.shrink2(Vec2::new(2.0, 1.0)), Rounding::same(7.0), alpha(pal.accent, 44));
                                    } else if resp.hovered() {
                                        p.rect_filled(rect.shrink2(Vec2::new(2.0, 1.0)), Rounding::same(7.0), alpha(pal.card_hi, 200));
                                    }
                                    let ir = egui::Rect::from_center_size(
                                        egui::pos2(rect.left() + 22.0, rect.center().y),
                                        Vec2::splat(18.0),
                                    );
                                    Icon::Folder.paint(p, ir, if is_sel { pal.accent } else { pal.muted }, 0.95);
                                    text::paint_text(
                                        p,
                                        egui::pos2(rect.left() + 42.0, rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        &ent.name,
                                        semibold(13.0),
                                        if is_sel { pal.text } else { pal.text },
                                    );
                                }
                                if let Some(dir) = enter {
                                    self.go(dir);
                                }
                            });
                    });

                if let Some(err) = &self.error {
                    ui.add_space(6.0);
                    text::label_wrapped(ui, err, egui::FontId::proportional(12.0), pal.err);
                }

                ui.add_space(8.0);

                // New folder row
                ui.horizontal(|ui| {
                    let te = egui::TextEdit::singleline(&mut self.new_folder)
                        .hint_text("New folder name…")
                        .frame(false)
                        .desired_width(f32::INFINITY)
                        .font(egui::FontId::proportional(13.0));
                    Frame::none()
                        .fill(pal.input)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .rounding(Rounding::same(9.0))
                        .inner_margin(Margin::symmetric(10.0, 8.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width() - 92.0);
                            ui.add(te);
                        });
                    let can_create = !self.new_folder.trim().is_empty();
                    if button_sized(
                        ui,
                        "Create",
                        Some(Icon::Plus),
                        BtnKind::Secondary,
                        Vec2::new(84.0, 34.0),
                        can_create,
                    )
                    .clicked()
                    {
                        let name = self.new_folder.trim().to_string();
                        let target = self.cwd.join(&name);
                        match std::fs::create_dir(&target) {
                            Ok(()) => {
                                self.new_folder.clear();
                                self.go(target);
                            }
                            Err(e) => self.error = Some(format!("Couldn't create folder: {e}")),
                        }
                    }
                });

                ui.add_space(12.0);
                widgets::divider(ui);
                ui.add_space(8.0);

                // Footer
                ui.horizontal(|ui| {
                    let dest = self.selected.clone().unwrap_or_else(|| self.cwd.clone());
                    let name = dest
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| dest.to_string_lossy().to_string());
                    let selecting = format!("Selecting: {name}");
                    text::label_truncated(
                        ui,
                        &selecting,
                        egui::FontId::proportional(12.0),
                        pal.muted,
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button_sized(ui, "Cancel", None, BtnKind::Secondary, Vec2::new(84.0, 34.0), true).clicked() {
                            self.open = false;
                        }
                        if button_sized(ui, "Select folder", Some(Icon::Check), BtnKind::Primary, Vec2::new(132.0, 34.0), true).clicked() {
                            chosen = Some(dest.clone());
                            self.open = false;
                        }
                    });
                });
            });

        chosen
    }
}

/// Shorten a path from the left, keeping the tail readable.
pub fn shorten_path(path: &Path, max_chars: usize) -> String {
    let s = path.to_string_lossy();
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let tail: String = s.chars().skip(count - keep).collect();
    format!("…{tail}")
}
