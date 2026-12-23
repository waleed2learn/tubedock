use crate::config::ACCENTS;
use egui::epaint::Shadow;
use egui::{
    Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Margin, Rounding, Stroke,
    TextStyle, Visuals,
};

pub fn c(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// Blend `a` toward `b` by `t` (0..=1).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub card: Color32,
    pub card_hi: Color32,
    pub input: Color32,
    pub border: Color32,
    pub border_hi: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub accent2: Color32,
    pub on_accent: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub err: Color32,
}

impl Palette {
    pub fn from_index(idx: usize) -> Self {
        let (_, a, b) = ACCENTS[idx.min(ACCENTS.len() - 1)];
        Self {
            bg: c(12, 14, 18),
            panel: c(17, 20, 26),
            card: c(22, 26, 34),
            card_hi: c(29, 34, 44),
            input: c(13, 16, 21),
            border: c(38, 44, 57),
            border_hi: c(56, 65, 83),
            text: c(232, 237, 245),
            muted: c(142, 152, 170),
            faint: c(92, 101, 118),
            accent: c(a[0], a[1], a[2]),
            accent2: c(b[0], b[1], b[2]),
            on_accent: c(255, 255, 255),
            ok: c(63, 196, 128),
            warn: c(240, 178, 70),
            err: c(248, 96, 96),
        }
    }
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("td-semibold".into()))
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("td-bold".into()))
}

fn font_candidates() -> [(&'static str, &'static str, &'static str); 3] {
    [
        (
            "/usr/share/fonts/truetype/open-sans/OpenSans-Regular.ttf",
            "/usr/share/fonts/truetype/open-sans/OpenSans-Semibold.ttf",
            "/usr/share/fonts/truetype/open-sans/OpenSans-Bold.ttf",
        ),
        (
            "/usr/share/fonts/truetype/inter/Inter-Regular.ttf",
            "/usr/share/fonts/truetype/inter/Inter-SemiBold.ttf",
            "/usr/share/fonts/truetype/inter/Inter-Bold.ttf",
        ),
        (
            "/usr/share/fonts/opentype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/opentype/noto/NotoSans-SemiBold.ttf",
            "/usr/share/fonts/opentype/noto/NotoSans-Bold.ttf",
        ),
    ]
}

fn load_fonts() -> Option<(Vec<u8>, Vec<u8>, Vec<u8>)> {
    let mut extra: Vec<(String, String, String)> = font_candidates()
        .iter()
        .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()))
        .collect();
    if let Some(home) = dirs::home_dir() {
        let f = home.join(".local/share/fonts");
        let s = f.to_string_lossy().to_string();
        extra.insert(
            0,
            (
                format!("{s}/Inter-Regular.ttf"),
                format!("{s}/Inter-SemiBold.ttf"),
                format!("{s}/Inter-Bold.ttf"),
            ),
        );
        extra.insert(
            0,
            (
                format!("{s}/OpenSans-Regular.ttf"),
                format!("{s}/OpenSans-Semibold.ttf"),
                format!("{s}/OpenSans-Bold.ttf"),
            ),
        );
    }
    for (reg, semi, bold) in extra {
        if let (Ok(r), Ok(s), Ok(b)) = (
            std::fs::read(&reg),
            std::fs::read(&semi),
            std::fs::read(&bold),
        ) {
            return Some((r, s, b));
        }
    }
    None
}

fn arabic_font_candidates() -> Vec<String> {
    let mut paths = vec![
        "/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf".to_string(),
        "/usr/share/fonts/truetype/noto/NotoNaskhArabic-Regular.ttf".to_string(),
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".to_string(),
        "/usr/share/fonts/truetype/freefont/FreeSans.ttf".to_string(),
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf".to_string(),
    ];
    if let Some(home) = dirs::home_dir() {
        let dir = home.join(".local/share/fonts");
        for name in ["NotoSansArabic-Regular.ttf", "DejaVuSans.ttf", "Amiri-Regular.ttf"] {
            paths.insert(0, dir.join(name).to_string_lossy().to_string());
        }
    }
    paths
}

fn load_arabic_font() -> Option<Vec<u8>> {
    for path in arabic_font_candidates() {
        if let Ok(bytes) = std::fs::read(&path) {
            if !bytes.is_empty() {
                return Some(bytes);
            }
        }
    }
    None
}

fn append_arabic(family: &mut Vec<String>, arabic_loaded: bool) {
    if arabic_loaded && !family.iter().any(|f| f == "td-arabic") {
        family.push("td-arabic".to_string());
    }
}

pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let arabic_loaded = if let Some(arabic) = load_arabic_font() {
        fonts
            .font_data
            .insert("td-arabic".into(), FontData::from_owned(arabic));
        true
    } else {
        false
    };

    if let Some((reg, semi, bold)) = load_fonts() {
        fonts
            .font_data
            .insert("td-reg".into(), FontData::from_owned(reg));
        fonts
            .font_data
            .insert("td-semi".into(), FontData::from_owned(semi));
        fonts
            .font_data
            .insert("td-bold".into(), FontData::from_owned(bold));

        let prop = fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .clone();
        // Custom UI font first, then egui's built-ins (emoji, fallbacks), then
        // an Arabic-capable system font for shaped Arabic text.
        let mut regular = vec!["td-reg".to_string()];
        regular.extend(prop.iter().cloned());
        append_arabic(&mut regular, arabic_loaded);
        fonts.families.insert(FontFamily::Proportional, regular);

        let mut semi_family = vec!["td-semi".to_string(), "td-reg".to_string()];
        semi_family.extend(prop.iter().cloned());
        append_arabic(&mut semi_family, arabic_loaded);
        fonts.families.insert(
            FontFamily::Name("td-semibold".into()),
            semi_family,
        );

        let mut bold_family = vec!["td-bold".to_string(), "td-semi".to_string(), "td-reg".to_string()];
        bold_family.extend(prop.iter().cloned());
        append_arabic(&mut bold_family, arabic_loaded);
        fonts
            .families
            .insert(FontFamily::Name("td-bold".into()), bold_family);
    } else {
        let mut prop = fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .clone();
        append_arabic(&mut prop, arabic_loaded);
        fonts.families.insert(FontFamily::Proportional, prop.clone());
        fonts
            .families
            .insert(FontFamily::Name("td-semibold".into()), prop.clone());
        fonts
            .families
            .insert(FontFamily::Name("td-bold".into()), prop);
    }

    // Keep Latin monospace for logs, but fall back to Arabic when a log line
    // contains an Arabic title or filename.
    let mut mono = fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .clone();
    append_arabic(&mut mono, arabic_loaded);
    fonts.families.insert(FontFamily::Monospace, mono);

    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &Context, p: &Palette) {
    let mut style = (*ctx.style()).clone();

    let mut v = Visuals::dark();
    v.override_text_color = Some(p.text);
    v.panel_fill = p.bg;
    v.window_fill = p.panel;
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_rounding = Rounding::same(16.0);
    v.window_shadow = Shadow {
        offset: egui::vec2(0.0, 18.0),
        blur: 48.0,
        spread: 0.0,
        color: Color32::from_black_alpha(150),
    };
    v.popup_shadow = Shadow {
        offset: egui::vec2(0.0, 8.0),
        blur: 24.0,
        spread: 0.0,
        color: Color32::from_black_alpha(110),
    };
    v.menu_rounding = Rounding::same(10.0);
    v.extreme_bg_color = p.input;
    v.faint_bg_color = p.card;
    v.code_bg_color = p.input;
    v.selection.bg_fill = alpha(p.accent, 80);
    v.selection.stroke = Stroke::new(1.0_f32, p.accent);
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.err;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.card;
    w.noninteractive.weak_bg_fill = p.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.noninteractive.rounding = Rounding::same(10.0);

    w.inactive.bg_fill = p.card_hi;
    w.inactive.weak_bg_fill = p.card_hi;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    w.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.inactive.rounding = Rounding::same(9.0);

    w.hovered.bg_fill = mix(p.card_hi, p.border_hi, 0.55);
    w.hovered.weak_bg_fill = mix(p.card_hi, p.border_hi, 0.55);
    w.hovered.bg_stroke = Stroke::new(1.0_f32, p.border_hi);
    w.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.hovered.rounding = Rounding::same(9.0);

    w.active.bg_fill = mix(p.card_hi, p.accent, 0.25);
    w.active.weak_bg_fill = mix(p.card_hi, p.accent, 0.25);
    w.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    w.active.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.active.rounding = Rounding::same(9.0);

    w.open.bg_fill = p.card_hi;
    w.open.weak_bg_fill = p.card_hi;
    w.open.bg_stroke = Stroke::new(1.0_f32, p.border_hi);
    w.open.fg_stroke = Stroke::new(1.0_f32, p.text);
    w.open.rounding = Rounding::same(9.0);

    style.visuals = v;

    style.text_styles = [
        (TextStyle::Heading, bold(22.0)),
        (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
        (TextStyle::Button, semibold(13.5)),
        (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional)),
        (
            TextStyle::Monospace,
            FontId::new(11.5, FontFamily::Monospace),
        ),
    ]
    .into();

    let sp = &mut style.spacing;
    sp.item_spacing = egui::vec2(8.0, 8.0);
    sp.button_padding = egui::vec2(12.0, 6.0);
    sp.interact_size = egui::vec2(32.0, 30.0);
    sp.window_margin = Margin::same(18.0);
    sp.menu_margin = Margin::same(6.0);
    sp.scroll = egui::style::ScrollStyle::thin();
    sp.scroll.floating = false;
    sp.scroll.bar_width = 8.0;
    sp.scroll.bar_inner_margin = 2.0;
    sp.scroll.bar_outer_margin = 2.0;
    sp.scroll.dormant_background_opacity = 0.0;
    sp.scroll.active_background_opacity = 1.0;
    sp.scroll.interact_background_opacity = 1.0;

    ctx.set_style(style);
}

/// A horizontal two-colour gradient filled rounded rectangle, built as a mesh
/// with per-strip rounded ends so it stays crisp at any radius.
pub fn gradient_round_rect(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    left: Color32,
    right: Color32,
) {
    use egui::epaint::{Vertex, WHITE_UV};
    let r = radius.min(rect.height() / 2.0).min(rect.width() / 2.0).max(0.0);
    let mut mesh = egui::Mesh::default();
    let n = 28usize;
    let mut prev: Option<(egui::Pos2, egui::Pos2, Color32)> = None;
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let x = rect.left() + (rect.right() - rect.left()) * t;
        let dx = if x < rect.left() + r {
            rect.left() + r - x
        } else if x > rect.right() - r {
            x - (rect.right() - r)
        } else {
            0.0
        };
        let off = if dx > 0.0 {
            r - (r * r - dx * dx).max(0.0).sqrt()
        } else {
            0.0
        };
        let top = egui::pos2(x, rect.top() + off);
        let bot = egui::pos2(x, rect.bottom() - off);
        let col = mix(left, right, t);
        if let Some((pt, pb, pc)) = prev {
            let base = mesh.vertices.len() as u32;
            mesh.vertices.push(Vertex { pos: pt, uv: WHITE_UV, color: pc });
            mesh.vertices.push(Vertex { pos: pb, uv: WHITE_UV, color: pc });
            mesh.vertices.push(Vertex { pos: bot, uv: WHITE_UV, color: col });
            mesh.vertices.push(Vertex { pos: top, uv: WHITE_UV, color: col });
            mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        prev = Some((top, bot, col));
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Soft drop shadow under a rounded rect (a few stacked translucent layers).
#[allow(dead_code)]
pub fn soft_shadow(painter: &egui::Painter, rect: egui::Rect, radius: f32, spread: f32, strength: u8) {
    let layers = 6;
    for i in 0..layers {
        let t = (i as f32 + 1.0) / layers as f32;
        let grow = spread * t;
        let a = (strength as f32 * (1.0 - t) / layers as f32 * 1.6) as u8;
        painter.rect_filled(
            rect.expand(grow).translate(egui::vec2(0.0, 2.0 + grow * 0.35)),
            Rounding::same(radius + grow),
            Color32::from_black_alpha(a),
        );
    }
}
