use crate::text;
use crate::theme::{alpha, gradient_round_rect, mix, semibold, Palette};
use egui::{
    Align2, Color32, CursorIcon, Pos2, Rect, Response, Rounding, Sense, Shape, Stroke, Ui, Vec2,
};
use std::f32::consts::PI;

// ───────────────────────────── Icons ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Icon {
    Download,
    Play,
    Pause,
    Stop,
    Folder,
    Sliders,
    Close,
    Refresh,
    ChevronDown,
    ChevronRight,
    ChevronUp,
    Check,
    Alert,
    Trash,
    Music,
    Film,
    List,
    Paste,
    External,
    Plus,
    Minus,
    Info,
    Clock,
    ArrowRight,
    Search,
    Layers,
}

fn np(rect: Rect, x: f32, y: f32) -> Pos2 {
    Pos2::new(rect.left() + rect.width() * x, rect.top() + rect.height() * y)
}

impl Icon {
    /// Paint the icon centred in `rect`.
    pub fn paint(self, painter: &egui::Painter, rect: Rect, color: Color32, weight: f32) {
        let side = rect.width().min(rect.height()) * 0.62;
        let r = Rect::from_center_size(rect.center(), Vec2::splat(side));
        let sw = (side * 0.115 * weight).clamp(1.4, 3.0);
        let st = Stroke::new(sw, color);
        let line = |pts: &[(f32, f32)]| {
            let v: Vec<Pos2> = pts.iter().map(|(x, y)| np(r, *x, *y)).collect();
            painter.add(Shape::line(v, st));
        };
        let closed = |pts: &[(f32, f32)]| {
            let v: Vec<Pos2> = pts.iter().map(|(x, y)| np(r, *x, *y)).collect();
            painter.add(Shape::closed_line(v, st));
        };
        let dot = |x: f32, y: f32, rad: f32| {
            painter.circle_filled(np(r, x, y), rad * side, color);
        };
        let seg = |a: (f32, f32), b: (f32, f32)| {
            painter.line_segment([np(r, a.0, a.1), np(r, b.0, b.1)], st);
        };

        match self {
            Icon::Download => {
                seg((0.5, 0.04), (0.5, 0.60));
                line(&[(0.24, 0.36), (0.5, 0.64), (0.76, 0.36)]);
                line(&[(0.06, 0.70), (0.06, 0.96), (0.94, 0.96), (0.94, 0.70)]);
            }
            Icon::Play => {
                let pts = vec![np(r, 0.22, 0.06), np(r, 0.94, 0.50), np(r, 0.22, 0.94)];
                painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
            }
            Icon::Pause => {
                let radius = Rounding::same(side * 0.07);
                painter.rect_filled(
                    Rect::from_min_max(np(r, 0.22, 0.12), np(r, 0.40, 0.88)),
                    radius,
                    color,
                );
                painter.rect_filled(
                    Rect::from_min_max(np(r, 0.60, 0.12), np(r, 0.78, 0.88)),
                    radius,
                    color,
                );
            }
            Icon::Stop => {
                painter.rect_filled(
                    Rect::from_min_max(np(r, 0.16, 0.16), np(r, 0.84, 0.84)),
                    Rounding::same(side * 0.14),
                    color,
                );
            }
            Icon::Folder => {
                closed(&[
                    (0.04, 0.92),
                    (0.04, 0.14),
                    (0.40, 0.14),
                    (0.50, 0.30),
                    (0.96, 0.30),
                    (0.96, 0.92),
                ]);
            }
            Icon::Sliders => {
                seg((0.04, 0.18), (0.96, 0.18));
                seg((0.04, 0.50), (0.96, 0.50));
                seg((0.04, 0.82), (0.96, 0.82));
                dot(0.32, 0.18, 0.15);
                dot(0.68, 0.50, 0.15);
                dot(0.42, 0.82, 0.15);
            }
            Icon::Close => {
                seg((0.14, 0.14), (0.86, 0.86));
                seg((0.86, 0.14), (0.14, 0.86));
            }
            Icon::Refresh => {
                // ~280° arc with an arrowhead.
                let cx = 0.5;
                let cy = 0.52;
                let rad = 0.40;
                let start = -50.0_f32.to_radians();
                let sweep = 290.0_f32.to_radians();
                let mut pts = Vec::new();
                let steps = 26;
                for i in 0..=steps {
                    let a = start + sweep * (i as f32 / steps as f32);
                    pts.push(np(r, cx + rad * a.cos(), cy + rad * a.sin()));
                }
                let end = *pts.last().unwrap();
                let a = start + sweep;
                let tx = -a.sin();
                let ty = a.cos();
                // Arrowhead points back along the tangent.
                let ah = side * 0.24;
                let p1 = Pos2::new(end.x - tx * ah + ty * ah * 0.62, end.y - ty * ah - tx * ah * 0.62);
                let p2 = Pos2::new(end.x - tx * ah - ty * ah * 0.62, end.y - ty * ah + tx * ah * 0.62);
                painter.add(Shape::line(pts, st));
                painter.add(Shape::line(vec![p1, end, p2], st));
            }
            Icon::ChevronDown => line(&[(0.18, 0.34), (0.5, 0.66), (0.82, 0.34)]),
            Icon::ChevronUp => line(&[(0.18, 0.66), (0.5, 0.34), (0.82, 0.66)]),
            Icon::ChevronRight => line(&[(0.34, 0.18), (0.66, 0.5), (0.34, 0.82)]),
            Icon::Check => line(&[(0.12, 0.54), (0.40, 0.82), (0.88, 0.20)]),
            Icon::Alert => {
                closed(&[(0.5, 0.08), (0.96, 0.92), (0.04, 0.92)]);
                seg((0.5, 0.38), (0.5, 0.64));
                dot(0.5, 0.79, 0.055);
            }
            Icon::Trash => {
                seg((0.08, 0.22), (0.92, 0.22));
                line(&[(0.34, 0.22), (0.34, 0.08), (0.66, 0.08), (0.66, 0.22)]);
                line(&[(0.18, 0.22), (0.25, 0.94), (0.75, 0.94), (0.82, 0.22)]);
                seg((0.41, 0.40), (0.41, 0.76));
                seg((0.59, 0.40), (0.59, 0.76));
            }
            Icon::Music => {
                dot(0.22, 0.78, 0.15);
                dot(0.74, 0.68, 0.15);
                seg((0.35, 0.78), (0.35, 0.18));
                seg((0.87, 0.68), (0.87, 0.08));
                line(&[(0.35, 0.18), (0.87, 0.08)]);
            }
            Icon::Film => {
                painter.rect_stroke(
                    Rect::from_min_max(np(r, 0.06, 0.14), np(r, 0.94, 0.86)),
                    Rounding::same(side * 0.10),
                    st,
                );
                seg((0.32, 0.14), (0.32, 0.86));
                seg((0.68, 0.14), (0.68, 0.86));
            }
            Icon::List => {
                for y in [0.2, 0.5, 0.8] {
                    dot(0.10, y, 0.065);
                    seg((0.34, y), (0.94, y));
                }
            }
            Icon::Paste => {
                painter.rect_stroke(
                    Rect::from_min_max(np(r, 0.16, 0.16), np(r, 0.84, 0.96)),
                    Rounding::same(side * 0.10),
                    st,
                );
                painter.rect_filled(
                    Rect::from_min_max(np(r, 0.32, 0.02), np(r, 0.68, 0.22)),
                    Rounding::same(side * 0.06),
                    color,
                );
            }
            Icon::External => {
                line(&[(0.56, 0.06), (0.94, 0.06), (0.94, 0.44)]);
                seg((0.94, 0.06), (0.46, 0.54));
                line(&[(0.78, 0.54), (0.78, 0.94), (0.06, 0.94), (0.06, 0.22), (0.46, 0.22)]);
            }
            Icon::Plus => {
                seg((0.5, 0.12), (0.5, 0.88));
                seg((0.12, 0.5), (0.88, 0.5));
            }
            Icon::Minus => seg((0.12, 0.5), (0.88, 0.5)),
            Icon::Info => {
                painter.circle_stroke(np(r, 0.5, 0.5), side * 0.45, st);
                seg((0.5, 0.44), (0.5, 0.72));
                dot(0.5, 0.27, 0.06);
            }
            Icon::Clock => {
                painter.circle_stroke(np(r, 0.5, 0.5), side * 0.45, st);
                seg((0.5, 0.22), (0.5, 0.52));
                seg((0.5, 0.52), (0.72, 0.64));
            }
            Icon::ArrowRight => {
                seg((0.08, 0.5), (0.90, 0.5));
                line(&[(0.60, 0.20), (0.90, 0.5), (0.60, 0.80)]);
            }
            Icon::Search => {
                painter.circle_stroke(np(r, 0.42, 0.42), side * 0.32, st);
                seg((0.66, 0.66), (0.94, 0.94));
            }
            Icon::Layers => {
                line(&[(0.5, 0.06), (0.96, 0.32), (0.5, 0.58), (0.04, 0.32), (0.5, 0.06)]);
                line(&[(0.04, 0.54), (0.5, 0.80), (0.96, 0.54)]);
                line(&[(0.04, 0.74), (0.5, 0.98), (0.96, 0.74)]);
            }
        }
    }
}

// ───────────────────────────── Buttons ─────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum BtnKind {
    Primary,
    Secondary,
    Soft,
    Ghost,
    Danger,
}

pub fn button(
    ui: &mut Ui,
    label: &str,
    icon: Option<Icon>,
    kind: BtnKind,
    height: f32,
    enabled: bool,
) -> Response {
    let size = Vec2::new(ui.available_width(), height);
    button_sized(ui, label, icon, kind, size, enabled)
}

pub fn button_sized(
    ui: &mut Ui,
    label: &str,
    icon: Option<Icon>,
    kind: BtnKind,
    size: Vec2,
    enabled: bool,
) -> Response {
    let pal = ui.data(|d| d.get_temp::<Palette>(egui::Id::new("td-palette")).unwrap_or(Palette::from_index(0)));
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let resp = if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let hovered = enabled && resp.hovered();
    let down = enabled && resp.is_pointer_button_down_on();
    let radius = 11.0_f32.min(size.y / 2.0);
    let rounding = Rounding::same(radius);
    let painter = ui.painter();

    // (fill_left, fill_right, fg, border)
    let (fl, fr, fg, border) = match kind {
        BtnKind::Primary => {
            if !enabled {
                (alpha(pal.accent, 70), alpha(pal.accent2, 70), alpha(pal.on_accent, 150), Color32::TRANSPARENT)
            } else if down {
                (mix(pal.accent, Color32::BLACK, 0.12), mix(pal.accent2, Color32::BLACK, 0.12), pal.on_accent, Color32::TRANSPARENT)
            } else if hovered {
                (mix(pal.accent, Color32::WHITE, 0.10), mix(pal.accent2, Color32::WHITE, 0.10), pal.on_accent, Color32::TRANSPARENT)
            } else {
                (pal.accent, pal.accent2, pal.on_accent, Color32::TRANSPARENT)
            }
        }
        BtnKind::Secondary => {
            let fill = if hovered {
                mix(pal.card_hi, pal.border_hi, 0.45)
            } else {
                pal.card_hi
            };
            let fg = if enabled { pal.text } else { pal.faint };
            let b = if hovered { pal.border_hi } else { pal.border };
            (fill, fill, fg, b)
        }
        BtnKind::Soft => {
            let a = if !enabled { 22 } else if hovered { 58 } else { 40 };
            let fill = alpha(pal.accent, a);
            let fg = if enabled {
                mix(pal.accent, Color32::WHITE, 0.35)
            } else {
                pal.faint
            };
            (fill, fill, fg, alpha(pal.accent, if hovered { 170 } else { 90 }))
        }
        BtnKind::Ghost => {
            let fill = if hovered {
                alpha(pal.card_hi, 220)
            } else {
                Color32::TRANSPARENT
            };
            let fg = if !enabled {
                pal.faint
            } else if hovered {
                pal.text
            } else {
                pal.muted
            };
            (fill, fill, fg, Color32::TRANSPARENT)
        }
        BtnKind::Danger => {
            let a = if !enabled { 20 } else if hovered { 64 } else { 38 };
            let fill = alpha(pal.err, a);
            let fg = if enabled { pal.err } else { pal.faint };
            (fill, fill, fg, alpha(pal.err, if hovered { 170 } else { 90 }))
        }
    };

    if kind == BtnKind::Primary && enabled {
        if size.y > 4.0 {
            // subtle glow under primary buttons
            painter.rect_filled(
                rect.expand(1.0).translate(egui::vec2(0.0, 1.5)),
                Rounding::same(radius + 1.0),
                alpha(pal.accent, if hovered { 60 } else { 36 }),
            );
        }
        gradient_round_rect(painter, rect, radius, fl, fr);
    } else if fl != Color32::TRANSPARENT {
        painter.rect_filled(rect, rounding, fl);
    }
    if border != Color32::TRANSPARENT {
        painter.rect_stroke(rect.shrink(0.5), rounding, Stroke::new(1.0_f32, border));
    }
    if resp.has_focus() {
        painter.rect_stroke(rect.shrink(0.5), rounding, Stroke::new(1.5_f32, alpha(pal.accent, 200)));
    }

    // Content
    let font = semibold(if size.y >= 42.0 { 14.5 } else { 13.0 });
    let icon_px = (size.y * 0.42).clamp(14.0, 20.0);
    let gap = 8.0;
    if label.is_empty() {
        if let Some(ic) = icon {
            let ir = Rect::from_center_size(rect.center(), Vec2::splat(icon_px + 4.0));
            ic.paint(painter, ir, fg, 1.0);
        }
    } else {
        let galley = text::layout_text(painter, label, font, fg);
        let tw = galley.size().x;
        let iw = if icon.is_some() { icon_px + gap } else { 0.0 };
        let total = tw + iw;
        let start = rect.center().x - total / 2.0;
        if let Some(ic) = icon {
            let ir = Rect::from_center_size(
                Pos2::new(start + icon_px / 2.0, rect.center().y),
                Vec2::splat(icon_px + 4.0),
            );
            ic.paint(painter, ir, fg, 1.0);
        }
        let ty = rect.center().y - galley.size().y / 2.0;
        painter.galley(Pos2::new(start + iw, ty), galley, fg);
    }
    resp
}

pub fn icon_button(ui: &mut Ui, icon: Icon, kind: BtnKind, size: Vec2, enabled: bool) -> Response {
    button_sized(ui, "", Some(icon), kind, size, enabled)
}

// ───────────────────────────── Chips ─────────────────────────────

fn paint_chip(
    ui: &mut Ui,
    label: &str,
    selected: bool,
    size: Vec2,
    enabled: bool,
    pal: &Palette,
) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let resp = if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let hovered = enabled && resp.hovered();
    let radius = 9.0_f32.min(size.y / 2.0);
    let rounding = Rounding::same(radius);
    let (fill, stroke, fg) = if selected {
        (
            alpha(pal.accent, 46),
            pal.accent,
            mix(pal.accent, Color32::WHITE, 0.55),
        )
    } else if !enabled {
        (pal.input, alpha(pal.border, 120), pal.faint)
    } else if hovered {
        (
            mix(pal.card_hi, pal.border_hi, 0.4),
            pal.border_hi,
            pal.text,
        )
    } else {
        (pal.input, pal.border, pal.muted)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, rounding, fill);
    if selected && enabled {
        painter.rect_filled(rect.shrink(0.5), rounding, alpha(pal.accent, if hovered { 30 } else { 16 }));
    }
    painter.rect_stroke(
        rect.shrink(0.5),
        rounding,
        Stroke::new(if selected { 1.3_f32 } else { 1.0_f32 }, stroke),
    );
    let font = if selected { semibold(13.0) } else { semibold(12.5) };
    let galley = text::layout_text(painter, label, font, fg);
    let pos = Pos2::new(
        rect.center().x - galley.size().x / 2.0,
        rect.center().y - galley.size().y / 2.0,
    );
    painter.galley(pos, galley, fg);
    resp
}

pub fn chip_sized(ui: &mut Ui, label: &str, selected: bool, size: Vec2, enabled: bool) -> Response {
    let pal = ui.data(|d| d.get_temp::<Palette>(egui::Id::new("td-palette")).unwrap_or(Palette::from_index(0)));
    paint_chip(ui, label, selected, size, enabled, &pal)
}

/// Auto-width chip.
pub fn chip(ui: &mut Ui, label: &str, selected: bool, height: f32) -> Response {
    let pal = ui.data(|d| d.get_temp::<Palette>(egui::Id::new("td-palette")).unwrap_or(Palette::from_index(0)));
    let galley = text::layout_text(ui.painter(), label, semibold(12.5), pal.text);
    let w = galley.size().x + 26.0;
    paint_chip(ui, label, selected, Vec2::new(w, height), true, &pal)
}

/// A small coloured count pill, allocated inline.
pub fn pill(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) -> Response {
    let font = semibold(11.0);
    let galley = text::layout_text(ui.painter(), text, font, fg);
    let size = Vec2::new(galley.size().x + 14.0, galley.size().y + 5.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(size.y / 2.0), bg);
    painter.galley(
        Pos2::new(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        fg,
    );
    resp
}

/// Draws a free-standing pill at a given position (for overlays on thumbnails).
pub fn paint_pill(painter: &egui::Painter, pos: Pos2, text: &str, fg: Color32, bg: Color32) -> Rect {
    let galley = text::layout_text(painter, text, semibold(11.0), fg);
    let size = Vec2::new(galley.size().x + 12.0, galley.size().y + 5.0);
    let rect = Rect::from_min_size(pos, size);
    painter.rect_filled(rect, Rounding::same(size.y / 2.0), bg);
    painter.galley(
        Pos2::new(rect.center().x - galley.size().x / 2.0, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    rect
}

// ───────────────────────────── Toggle row ─────────────────────────────

pub fn toggle_row(ui: &mut Ui, title: &str, subtitle: &str, value: &mut bool) -> bool {
    let pal = ui.data(|d| d.get_temp::<Palette>(egui::Id::new("td-palette")).unwrap_or(Palette::from_index(0)));
    let width = ui.available_width();
    let h = if subtitle.is_empty() { 32.0 } else { 40.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, h), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let mut changed = false;
    if resp.clicked() {
        *value = !*value;
        changed = true;
    }
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let t = ui.ctx().animate_bool_with_time(resp.id.with("sw"), *value, 0.12);
        let painter = ui.painter();
        if hovered {
            painter.rect_filled(rect.expand2(egui::vec2(6.0, 0.0)), Rounding::same(8.0), alpha(pal.card_hi, 110));
        }
        // Labels
        let title_color = pal.text;
        text::paint_text(
            painter,
            Pos2::new(rect.left() + 2.0, if subtitle.is_empty() { rect.center().y } else { rect.top() + 11.0 }),
            if subtitle.is_empty() { Align2::LEFT_CENTER } else { Align2::LEFT_CENTER },
            title,
            semibold(13.0),
            title_color,
        );
        if !subtitle.is_empty() {
            text::paint_text(
                painter,
                Pos2::new(rect.left() + 2.0, rect.bottom() - 11.0),
                Align2::LEFT_CENTER,
                subtitle,
                egui::FontId::proportional(11.5),
                pal.muted,
            );
        }
        // Switch
        let sw_w = 36.0;
        let sw_h = 20.0;
        let sw_rect = Rect::from_center_size(
            Pos2::new(rect.right() - sw_w / 2.0 - 2.0, rect.center().y),
            Vec2::new(sw_w, sw_h),
        );
        let track = mix(pal.border, pal.accent, t);
        painter.rect_filled(sw_rect, Rounding::same(10.0), track);
        let knob_x = sw_rect.left() + 10.0 + (sw_w - 20.0) * t;
        painter.circle_filled(Pos2::new(knob_x, sw_rect.center().y), 7.0, if t > 0.5 { Color32::WHITE } else { pal.muted });
        if resp.has_focus() {
            painter.rect_stroke(sw_rect.expand(2.0), Rounding::same(12.0), Stroke::new(1.2_f32, alpha(pal.accent, 180)));
        }
    }
    changed
}

// ───────────────────────────── Progress ─────────────────────────────

/// Custom progress bar: track + gradient fill + optional moving sheen.
pub fn progress_bar(
    painter: &egui::Painter,
    rect: Rect,
    fraction: f32,
    pal: &Palette,
    active: bool,
    time: f64,
) {
    let radius = rect.height() / 2.0;
    let rounding = Rounding::same(radius);
    painter.rect_filled(rect, rounding, pal.input);
    painter.rect_stroke(rect.shrink(0.5), rounding, Stroke::new(1.0_f32, alpha(pal.border, 170)));

    let f = fraction.clamp(0.0, 1.0);
    let w = (rect.width() - 2.0) * f;
    if w > 2.0 {
        let fill = Rect::from_min_size(rect.min + egui::vec2(1.0, 1.0), Vec2::new(w.max(rect.height() - 2.0).min(rect.width() - 2.0), rect.height() - 2.0));
        gradient_round_rect(painter, fill, (rect.height() - 2.0) / 2.0, pal.accent, pal.accent2);
        if active {
            // moving sheen
            let phase = (time * 0.55).fract() as f32;
            let sheen_w = 46.0;
            let x = fill.left() - sheen_w + (fill.width() + sheen_w * 2.0) * phase;
            let x_mid = x.clamp(fill.left(), fill.right());
            let x0 = (x - sheen_w).clamp(fill.left(), fill.right());
            let x1 = (x + sheen_w).clamp(fill.left(), fill.right());
            let clip = fill.intersect(rect);
            if x1 > x0 && clip.width() > 1.0 {
                let mut mesh = egui::Mesh::default();
                let c0 = Color32::from_white_alpha(0);
                let cm = Color32::from_white_alpha(38);
                let verts = [(x0, c0), (x_mid, cm), (x1, c0)];
                for (vx, _) in verts {
                    let _ = vx;
                }
                let base = mesh.vertices.len() as u32;
                for (vx, vc) in verts {
                    mesh.vertices.push(egui::epaint::Vertex { pos: Pos2::new(vx, clip.top()), uv: egui::epaint::WHITE_UV, color: vc });
                    mesh.vertices.push(egui::epaint::Vertex { pos: Pos2::new(vx, clip.bottom()), uv: egui::epaint::WHITE_UV, color: vc });
                }
                mesh.indices.extend_from_slice(&[base, base + 1, base + 3, base, base + 3, base + 2, base + 2, base + 3, base + 5, base + 2, base + 5, base + 4]);
                painter.add(Shape::mesh(mesh));
            }
        }
    }
}

/// Indeterminate bar with a sliding segment (for analyzing / merging states).
pub fn indeterminate_bar(painter: &egui::Painter, rect: Rect, pal: &Palette, time: f64) {
    let radius = rect.height() / 2.0;
    painter.rect_filled(rect, Rounding::same(radius), pal.input);
    painter.rect_stroke(rect.shrink(0.5), Rounding::same(radius), Stroke::new(1.0_f32, alpha(pal.border, 170)));
    let seg_w = (rect.width() * 0.32).max(24.0);
    let span = rect.width() + seg_w;
    let x = rect.left() - seg_w + span * ((time * 0.55).fract() as f32);
    let x0 = x.max(rect.left() + 1.0);
    let x1 = (x + seg_w).min(rect.right() - 1.0);
    if x1 > x0 {
        gradient_round_rect(
            painter,
            Rect::from_min_max(Pos2::new(x0, rect.top() + 1.0), Pos2::new(x1, rect.bottom() - 1.0)),
            (rect.height() - 2.0) / 2.0,
            alpha(pal.accent, 0),
            pal.accent2,
        );
    }
}

/// Horizontal divider.
pub fn divider(ui: &mut Ui) {
    let pal = ui.data(|d| d.get_temp::<Palette>(egui::Id::new("td-palette")).unwrap_or(Palette::from_index(0)));
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment([rect.left_center(), rect.right_center()], Stroke::new(1.0_f32, pal.border));
}

/// Paint the app logo: a rounded gradient tile with a play + download mark.
pub fn paint_logo(painter: &egui::Painter, rect: Rect, pal: &Palette) {
    gradient_round_rect(painter, rect, 10.0, pal.accent, pal.accent2);
    // play triangle
    let c = rect.center();
    let s = rect.width();
    let pts = vec![
        Pos2::new(c.x - s * 0.11, c.y - s * 0.18),
        Pos2::new(c.x + s * 0.19, c.y),
        Pos2::new(c.x - s * 0.11, c.y + s * 0.18),
    ];
    painter.add(Shape::convex_polygon(pts, Color32::WHITE, Stroke::NONE));
}

/// Draw an arc spinner centred at `center`.
pub fn spinner(painter: &egui::Painter, center: Pos2, radius: f32, time: f64, color: Color32, bg: Color32) {
    painter.circle_stroke(center, radius, Stroke::new(2.5_f32, bg));
    let start = (time * 4.0) as f32;
    let mut pts = Vec::new();
    let steps = 16;
    for i in 0..=steps {
        let a = start + (PI * 1.35) * (i as f32 / steps as f32);
        pts.push(Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin()));
    }
    painter.add(Shape::line(pts, Stroke::new(2.5_f32, color)));
}
