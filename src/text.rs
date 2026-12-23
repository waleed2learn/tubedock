//! Display-only Arabic shaping and Unicode bidirectional reordering.
//!
//! egui 0.29 shapes and lays out text without Arabic contextual shaping or the
//! Unicode Bidirectional Algorithm. We keep all application data (titles,
//! paths, filenames, logs, URLs, config values) in its original logical form
//! and transform a temporary string only when painting it.
//!
//! The order of operations for every final display line is:
//!   1. Shape Arabic letters into their contextual presentation forms
//!      (including lam-alef ligatures and transparent diacritics).
//!   2. Resolve bidi levels, mirror paired punctuation in RTL runs, and
//!      reorder the line into visual order.
//!
//! Wrapping and truncation always operate on the original logical text, then
//! each resulting line is shaped and reordered on its own.

use egui::{Color32, FontId, Label, Painter, Pos2, Response, RichText, Ui};
use unicode_bidi::BidiInfo;

/// Arabic letters U+0621..=U+064A with their presentation forms.
///
/// `final_form` is `Some` for letters that can connect to a preceding letter
/// (right-joining and dual-joining); `initial`/`medial` are `Some` only for
/// dual-joining letters. Tatweel (U+0640) joins on both sides but its glyph is
/// unchanged.
#[derive(Clone, Copy)]
struct Form {
    isolated: char,
    final_form: Option<char>,
    initial: Option<char>,
    medial: Option<char>,
}

const FORMS: [Form; 42] = [
    /* U+0621 ء */
    Form {
        isolated: '\u{FE80}',
        final_form: None,
        initial: None,
        medial: None,
    },
    /* U+0622 آ */
    Form {
        isolated: '\u{FE81}',
        final_form: Some('\u{FE82}'),
        initial: None,
        medial: None,
    },
    /* U+0623 أ */
    Form {
        isolated: '\u{FE83}',
        final_form: Some('\u{FE84}'),
        initial: None,
        medial: None,
    },
    /* U+0624 ؤ */
    Form {
        isolated: '\u{FE85}',
        final_form: Some('\u{FE86}'),
        initial: None,
        medial: None,
    },
    /* U+0625 إ */
    Form {
        isolated: '\u{FE87}',
        final_form: Some('\u{FE88}'),
        initial: None,
        medial: None,
    },
    /* U+0626 ئ */
    Form {
        isolated: '\u{FE89}',
        final_form: Some('\u{FE8A}'),
        initial: Some('\u{FE8B}'),
        medial: Some('\u{FE8C}'),
    },
    /* U+0627 ا */
    Form {
        isolated: '\u{FE8D}',
        final_form: Some('\u{FE8E}'),
        initial: None,
        medial: None,
    },
    /* U+0628 ب */
    Form {
        isolated: '\u{FE8F}',
        final_form: Some('\u{FE90}'),
        initial: Some('\u{FE91}'),
        medial: Some('\u{FE92}'),
    },
    /* U+0629 ة */
    Form {
        isolated: '\u{FE93}',
        final_form: Some('\u{FE94}'),
        initial: None,
        medial: None,
    },
    /* U+062A ت */
    Form {
        isolated: '\u{FE95}',
        final_form: Some('\u{FE96}'),
        initial: Some('\u{FE97}'),
        medial: Some('\u{FE98}'),
    },
    /* U+062B ث */
    Form {
        isolated: '\u{FE99}',
        final_form: Some('\u{FE9A}'),
        initial: Some('\u{FE9B}'),
        medial: Some('\u{FE9C}'),
    },
    /* U+062C ج */
    Form {
        isolated: '\u{FE9D}',
        final_form: Some('\u{FE9E}'),
        initial: Some('\u{FE9F}'),
        medial: Some('\u{FEA0}'),
    },
    /* U+062D ح */
    Form {
        isolated: '\u{FEA1}',
        final_form: Some('\u{FEA2}'),
        initial: Some('\u{FEA3}'),
        medial: Some('\u{FEA4}'),
    },
    /* U+062E خ */
    Form {
        isolated: '\u{FEA5}',
        final_form: Some('\u{FEA6}'),
        initial: Some('\u{FEA7}'),
        medial: Some('\u{FEA8}'),
    },
    /* U+062F د */
    Form {
        isolated: '\u{FEA9}',
        final_form: Some('\u{FEAA}'),
        initial: None,
        medial: None,
    },
    /* U+0630 ذ */
    Form {
        isolated: '\u{FEAB}',
        final_form: Some('\u{FEAC}'),
        initial: None,
        medial: None,
    },
    /* U+0631 ر */
    Form {
        isolated: '\u{FEAD}',
        final_form: Some('\u{FEAE}'),
        initial: None,
        medial: None,
    },
    /* U+0632 ز */
    Form {
        isolated: '\u{FEAF}',
        final_form: Some('\u{FEB0}'),
        initial: None,
        medial: None,
    },
    /* U+0633 س */
    Form {
        isolated: '\u{FEB1}',
        final_form: Some('\u{FEB2}'),
        initial: Some('\u{FEB3}'),
        medial: Some('\u{FEB4}'),
    },
    /* U+0634 ش */
    Form {
        isolated: '\u{FEB5}',
        final_form: Some('\u{FEB6}'),
        initial: Some('\u{FEB7}'),
        medial: Some('\u{FEB8}'),
    },
    /* U+0635 ص */
    Form {
        isolated: '\u{FEB9}',
        final_form: Some('\u{FEBA}'),
        initial: Some('\u{FEBB}'),
        medial: Some('\u{FEBC}'),
    },
    /* U+0636 ض */
    Form {
        isolated: '\u{FEBD}',
        final_form: Some('\u{FEBE}'),
        initial: Some('\u{FEBF}'),
        medial: Some('\u{FEC0}'),
    },
    /* U+0637 ط */
    Form {
        isolated: '\u{FEC1}',
        final_form: Some('\u{FEC2}'),
        initial: Some('\u{FEC3}'),
        medial: Some('\u{FEC4}'),
    },
    /* U+0638 ظ */
    Form {
        isolated: '\u{FEC5}',
        final_form: Some('\u{FEC6}'),
        initial: Some('\u{FEC7}'),
        medial: Some('\u{FEC8}'),
    },
    /* U+0639 ع */
    Form {
        isolated: '\u{FEC9}',
        final_form: Some('\u{FECA}'),
        initial: Some('\u{FECB}'),
        medial: Some('\u{FECC}'),
    },
    /* U+063A غ */
    Form {
        isolated: '\u{FECD}',
        final_form: Some('\u{FECE}'),
        initial: Some('\u{FECF}'),
        medial: Some('\u{FED0}'),
    },
    /* U+063B ػ */
    Form {
        isolated: '\u{063B}',
        final_form: None,
        initial: None,
        medial: None,
    },
    /* U+063C ؼ */
    Form {
        isolated: '\u{063C}',
        final_form: None,
        initial: None,
        medial: None,
    },
    /* U+063D ؽ */
    Form {
        isolated: '\u{063D}',
        final_form: None,
        initial: None,
        medial: None,
    },
    /* U+063E ؾ */
    Form {
        isolated: '\u{063E}',
        final_form: None,
        initial: None,
        medial: None,
    },
    /* U+063F ؿ */
    Form {
        isolated: '\u{063F}',
        final_form: None,
        initial: None,
        medial: None,
    },
    /* U+0640 ـ */
    Form {
        isolated: '\u{0640}',
        final_form: Some('\u{0640}'),
        initial: Some('\u{0640}'),
        medial: Some('\u{0640}'),
    },
    /* U+0641 ف */
    Form {
        isolated: '\u{FED1}',
        final_form: Some('\u{FED2}'),
        initial: Some('\u{FED3}'),
        medial: Some('\u{FED4}'),
    },
    /* U+0642 ق */
    Form {
        isolated: '\u{FED5}',
        final_form: Some('\u{FED6}'),
        initial: Some('\u{FED7}'),
        medial: Some('\u{FED8}'),
    },
    /* U+0643 ك */
    Form {
        isolated: '\u{FED9}',
        final_form: Some('\u{FEDA}'),
        initial: Some('\u{FEDB}'),
        medial: Some('\u{FEDC}'),
    },
    /* U+0644 ل */
    Form {
        isolated: '\u{FEDD}',
        final_form: Some('\u{FEDE}'),
        initial: Some('\u{FEDF}'),
        medial: Some('\u{FEE0}'),
    },
    /* U+0645 م */
    Form {
        isolated: '\u{FEE1}',
        final_form: Some('\u{FEE2}'),
        initial: Some('\u{FEE3}'),
        medial: Some('\u{FEE4}'),
    },
    /* U+0646 ن */
    Form {
        isolated: '\u{FEE5}',
        final_form: Some('\u{FEE6}'),
        initial: Some('\u{FEE7}'),
        medial: Some('\u{FEE8}'),
    },
    /* U+0647 ه */
    Form {
        isolated: '\u{FEE9}',
        final_form: Some('\u{FEEA}'),
        initial: Some('\u{FEEB}'),
        medial: Some('\u{FEEC}'),
    },
    /* U+0648 و */
    Form {
        isolated: '\u{FEED}',
        final_form: Some('\u{FEEE}'),
        initial: None,
        medial: None,
    },
    /* U+0649 ى */
    Form {
        isolated: '\u{FEEF}',
        final_form: Some('\u{FEF0}'),
        initial: None,
        medial: None,
    },
    /* U+064A ي */
    Form {
        isolated: '\u{FEF1}',
        final_form: Some('\u{FEF2}'),
        initial: Some('\u{FEF3}'),
        medial: Some('\u{FEF4}'),
    },
];

fn form_for(c: char) -> Option<Form> {
    let code = c as u32;
    let idx = code.checked_sub(0x0621)? as usize;
    FORMS.get(idx).copied()
}

/// Diacritics and other transparent marks do not break Arabic joining.
fn is_transparent(c: char) -> bool {
    matches!(
        c,
        '\u{0610}'..='\u{061A}'
            | '\u{064B}'..='\u{065F}'
            | '\u{0670}'
            | '\u{06D6}'..='\u{06DC}'
            | '\u{06DF}'..='\u{06E4}'
            | '\u{06E7}'..='\u{06E8}'
            | '\u{06EA}'..='\u{06ED}'
            | '\u{08D3}'..='\u{08FF}'
    )
}

/// Combining marks (used to avoid splitting a mark from its base while wrapping).
fn is_combining_mark(c: char) -> bool {
    is_transparent(c) || matches!(c, '\u{0300}'..='\u{036F}' | '\u{1AB0}'..='\u{1AFF}')
}

fn is_alef_variant(c: char) -> bool {
    matches!(c, '\u{0622}' | '\u{0623}' | '\u{0625}' | '\u{0627}')
}

fn lam_alef_ligature(alef: char, final_form: bool) -> Option<char> {
    Some(match (alef, final_form) {
        ('\u{0622}', false) => '\u{FEF5}',
        ('\u{0622}', true) => '\u{FEF6}',
        ('\u{0623}', false) => '\u{FEF7}',
        ('\u{0623}', true) => '\u{FEF8}',
        ('\u{0625}', false) => '\u{FEF9}',
        ('\u{0625}', true) => '\u{FEFA}',
        ('\u{0627}', false) => '\u{FEFB}',
        ('\u{0627}', true) => '\u{FEFC}',
        _ => return None,
    })
}

fn prev_significant(chars: &[char], from: usize) -> Option<usize> {
    let mut i = from;
    while i > 0 {
        i -= 1;
        if !is_transparent(chars[i]) {
            return Some(i);
        }
    }
    None
}

fn next_significant(chars: &[char], from: usize) -> Option<usize> {
    let mut i = from + 1;
    while i < chars.len() {
        if !is_transparent(chars[i]) {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn can_connect_forward(c: char) -> bool {
    form_for(c).map(|f| f.initial.is_some()).unwrap_or(false)
}

fn can_connect_backward(c: char) -> bool {
    form_for(c).map(|f| f.final_form.is_some()).unwrap_or(false)
}

/// Shape one logical line of Arabic text into contextual presentation forms.
///
/// Non-Arabic characters are copied through untouched. The output is still in
/// logical order; call [`display_line`] to also apply bidi reordering.
pub fn shape_arabic_line(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len() + line.len() / 2);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];

        // Lam + alef variants form a single mandatory ligature. The ligature
        // takes the final form when the letter before lam connects to it,
        // otherwise the isolated form.
        if c == '\u{0644}' {
            if let Some(j) = next_significant(&chars, i) {
                if is_alef_variant(chars[j]) {
                    let prev_connects = prev_significant(&chars, i)
                        .map(|p| can_connect_forward(chars[p]) && can_connect_backward(c))
                        .unwrap_or(false);
                    if let Some(lig) = lam_alef_ligature(chars[j], prev_connects) {
                        out.push(lig);
                        // Keep any transparent marks that sat between lam and alef.
                        for mark in &chars[i + 1..j] {
                            out.push(*mark);
                        }
                        i = j + 1;
                        continue;
                    }
                }
            }
        }

        let Some(form) = form_for(c) else {
            out.push(c);
            i += 1;
            continue;
        };

        let connects_previous = prev_significant(&chars, i)
            .map(|p| can_connect_forward(chars[p]) && form.final_form.is_some())
            .unwrap_or(false);
        let connects_next = next_significant(&chars, i)
            .map(|n| form.initial.is_some() && can_connect_backward(chars[n]))
            .unwrap_or(false);

        let shaped = if connects_previous && connects_next {
            form.medial.or(form.initial).unwrap_or(form.isolated)
        } else if connects_previous {
            form.final_form.unwrap_or(form.isolated)
        } else if connects_next {
            form.initial.unwrap_or(form.isolated)
        } else {
            form.isolated
        };
        out.push(shaped);
        i += 1;
    }
    out
}

/// Characters that have a distinct mirrored glyph in right-to-left runs
/// (UAX #9 rule L4). Includes the common brackets, quotes and math symbols.
fn mirror_char(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '\u{00AB}' => '\u{00BB}', // « »
        '\u{00BB}' => '\u{00AB}',
        '\u{2039}' => '\u{203A}', // ‹ ›
        '\u{203A}' => '\u{2039}',
        '\u{2045}' => '\u{2046}',
        '\u{2046}' => '\u{2045}',
        '\u{207D}' => '\u{207E}',
        '\u{207E}' => '\u{207D}',
        '\u{208D}' => '\u{208E}',
        '\u{208E}' => '\u{208D}',
        '\u{2329}' => '\u{232A}',
        '\u{232A}' => '\u{2329}',
        '\u{2768}' => '\u{2769}',
        '\u{2769}' => '\u{2768}',
        '\u{276A}' => '\u{276B}',
        '\u{276B}' => '\u{276A}',
        '\u{2983}' => '\u{2984}',
        '\u{2984}' => '\u{2983}',
        '\u{2985}' => '\u{2986}',
        '\u{2986}' => '\u{2985}',
        '\u{2987}' => '\u{2988}',
        '\u{2988}' => '\u{2987}',
        '\u{2989}' => '\u{298A}',
        '\u{298A}' => '\u{2989}',
        '\u{3008}' => '\u{3009}',
        '\u{3009}' => '\u{3008}',
        '\u{300A}' => '\u{300B}',
        '\u{300B}' => '\u{300A}',
        '\u{300C}' => '\u{300D}',
        '\u{300D}' => '\u{300C}',
        '\u{300E}' => '\u{300F}',
        '\u{300F}' => '\u{300E}',
        '\u{3010}' => '\u{3011}',
        '\u{3011}' => '\u{3010}',
        '\u{3014}' => '\u{3015}',
        '\u{3015}' => '\u{3014}',
        '\u{3016}' => '\u{3017}',
        '\u{3017}' => '\u{3016}',
        '\u{3018}' => '\u{3019}',
        '\u{3019}' => '\u{3018}',
        '\u{301A}' => '\u{301B}',
        '\u{301B}' => '\u{301A}',
        '\u{FE59}' => '\u{FE5A}',
        '\u{FE5A}' => '\u{FE59}',
        '\u{FE5B}' => '\u{FE5C}',
        '\u{FE5C}' => '\u{FE5B}',
        '\u{FE5D}' => '\u{FE5E}',
        '\u{FE5E}' => '\u{FE5D}',
        '\u{FF08}' => '\u{FF09}',
        '\u{FF09}' => '\u{FF08}',
        '\u{FF3B}' => '\u{FF3D}',
        '\u{FF3D}' => '\u{FF3B}',
        '\u{FF5B}' => '\u{FF5D}',
        '\u{FF5D}' => '\u{FF5B}',
        '\u{FF5F}' => '\u{FF60}',
        '\u{FF60}' => '\u{FF5F}',
        '\u{FF62}' => '\u{FF63}',
        '\u{FF63}' => '\u{FF62}',
        _ => c,
    }
}

fn reorder_bidi_line(line: &str) -> String {
    if line.is_empty() {
        return String::new();
    }
    let bidi = BidiInfo::new(line, None);
    if !bidi.has_rtl() {
        return line.to_string();
    }

    let mut out = String::with_capacity(line.len());
    for para in &bidi.paragraphs {
        let range = para.range.clone();
        let levels = bidi.reordered_levels(para, range.clone());
        let para_text = &line[range.clone()];

        // UAX #9 L3: keep each combining mark attached to its base character
        // so reordering cannot move a mark across its base.
        // UAX #9 L4: mirror paired punctuation whose resolved level is RTL.
        let mut clusters: Vec<String> = Vec::new();
        let mut cluster_levels = Vec::new();
        let mut chars = para_text.char_indices().peekable();
        while let Some((idx, ch)) = chars.next() {
            let level = levels[range.start + idx];
            let mut cluster = String::new();
            if level.is_rtl() {
                cluster.push(mirror_char(ch));
            } else {
                cluster.push(ch);
            }
            while let Some(&(next_idx, next_ch)) = chars.peek() {
                if !is_combining_mark(next_ch) {
                    break;
                }
                chars.next();
                let next_level = levels[range.start + next_idx];
                if next_level.is_rtl() {
                    cluster.push(mirror_char(next_ch));
                } else {
                    cluster.push(next_ch);
                }
            }
            clusters.push(cluster);
            cluster_levels.push(level);
        }

        // UAX #9 L2: reorder clusters (not individual marks) into visual order.
        let order = BidiInfo::reorder_visual(&cluster_levels);
        for idx in order {
            out.push_str(&clusters[idx]);
        }
    }
    out
}

/// True if `text` contains characters that participate in right-to-left
/// layout. Plain English / digits / punctuation return `false`, allowing
/// callers to keep those strings byte-for-byte identical.
pub fn contains_rtl(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c,
            '\u{0590}'..='\u{08FF}'
                | '\u{200E}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FB1D}'..='\u{FDFF}'
                | '\u{FE70}'..='\u{FEFF}'
                | '\u{10800}'..='\u{10FFF}'
                | '\u{1E800}'..='\u{1EFFF}'
        )
    })
}

/// Shape and visually reorder one logical display line. Plain LTR text and
/// empty strings are returned unchanged.
pub fn display_line(line: &str) -> String {
    if line.is_empty() || !contains_rtl(line) {
        // Still pass through shaping for any Arabic presentation forms etc.;
        // contains_rtl covers those ranges, so non-RTL is already a no-op.
        return line.to_string();
    }
    let shaped = shape_arabic_line(line);
    reorder_bidi_line(&shaped)
}

/// Apply [`display_line`] independently to every line of `text`, preserving
/// the original newline layout.
pub fn display_text(text: &str) -> String {
    if text.is_empty() || !contains_rtl(text) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 16);
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        if let Some(core) = line.strip_suffix('\r') {
            out.push_str(&display_line(core));
            out.push('\r');
        } else {
            out.push_str(&display_line(line));
        }
    }
    out
}

/// Wrap logical text into logical lines using a caller-provided width measure.
///
/// Line breaks are chosen on the original logical text (at whitespace where
/// possible, otherwise between chars while keeping combining marks attached).
/// No shaping or reordering happens here; use `measure` on whatever the final
/// display of a candidate line will be.
pub fn wrap_logical_width<F>(text: &str, max_width: f32, measure: F) -> Vec<String>
where
    F: Fn(&str) -> f32,
{
    let mut out = Vec::new();
    for paragraph in text.split('\n') {
        wrap_paragraph(paragraph, max_width, &measure, &mut out);
    }
    out
}

fn wrap_paragraph<F>(line: &str, max_width: f32, measure: &F, out: &mut Vec<String>)
where
    F: Fn(&str) -> f32,
{
    if line.is_empty() {
        out.push(String::new());
        return;
    }
    let chars: Vec<char> = line.chars().collect();
    let mut current = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        // Keep a base character with its following combining marks.
        let start = i;
        i += 1;
        while i < chars.len() && is_combining_mark(chars[i]) {
            i += 1;
        }
        let cluster: String = chars[start..i].iter().collect();
        let candidate = format!("{current}{cluster}");
        if current.is_empty() || measure(candidate.trim_end()) <= max_width {
            current = candidate;
            continue;
        }

        // Candidate overflows: prefer breaking at the last whitespace in the
        // current logical line, otherwise break at this cluster boundary.
        if let Some(ws) = current
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map(|(idx, _)| idx)
        {
            let left = current[..ws].trim_end();
            let right = current[ws..].trim_start_matches(char::is_whitespace);
            if !left.is_empty() {
                out.push(left.to_string());
            }
            current = right.to_string();
            if cluster.chars().all(char::is_whitespace) {
                continue;
            }
            let candidate = format!("{current}{cluster}");
            if !current.is_empty() && measure(candidate.trim_end()) > max_width {
                out.push(current.trim_end().to_string());
                current = cluster;
            } else {
                current = candidate;
            }
        } else {
            out.push(current.trim_end().to_string());
            current = if cluster.chars().all(char::is_whitespace) {
                String::new()
            } else {
                cluster
            };
        }
    }
    if !current.is_empty() || out.is_empty() {
        out.push(current.trim_end().to_string());
    }
}

/// Truncate logical text to fit `max_width`, adding an ellipsis at the logical
/// end when needed. Returns logical text; the caller applies [`display_line`].
pub fn truncate_logical_width<F>(text: &str, max_width: f32, measure: F) -> String
where
    F: Fn(&str) -> f32,
{
    if measure(text) <= max_width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let ellipsis = '…';
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        let mut cand: String = chars[..mid].iter().collect();
        cand.push(ellipsis);
        if measure(&cand) <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    // Never end between a base character and a following combining mark.
    while lo > 0 && chars.get(lo).is_some_and(|c| is_combining_mark(*c)) {
        lo -= 1;
    }
    let mut out: String = chars[..lo].iter().collect();
    out.push(ellipsis);
    out
}

fn measure_display(ui: &Ui, logical: &str, font: &FontId, color: Color32) -> f32 {
    let shown = display_line(logical);
    ui.painter()
        .layout_no_wrap(shown, font.clone(), color)
        .size()
        .x
}

/// Return a display-ready, pre-wrapped string for a logical text block.
/// If the text has no RTL characters, it is returned unchanged so egui's
/// normal English wrapping stays exactly as before.
pub fn display_wrapped_to_width(
    ui: &Ui,
    text: &str,
    font: &FontId,
    color: Color32,
    max_width: f32,
) -> String {
    if text.is_empty() || !contains_rtl(text) {
        return text.to_string();
    }
    let logical_lines = wrap_logical_width(text, max_width.max(1.0), |s| {
        measure_display(ui, s, font, color)
    });
    logical_lines
        .iter()
        .map(|line| display_line(line))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Return a display-ready, single-line string truncated on the original
/// logical text to fit `max_width`.
pub fn display_truncated_to_width(
    ui: &Ui,
    text: &str,
    font: &FontId,
    color: Color32,
    max_width: f32,
) -> String {
    if text.is_empty() || !contains_rtl(text) {
        return text.to_string();
    }
    let logical = truncate_logical_width(text, max_width.max(1.0), |s| {
        measure_display(ui, s, font, color)
    });
    display_line(&logical)
}

/// Add a wrapped label whose line breaks and bidi runs are computed on the
/// logical text and shaped independently per final line.
pub fn label_wrapped(ui: &mut Ui, text: &str, font: FontId, color: Color32) -> Response {
    let width = (ui.available_width() - 1.0).max(1.0);
    let shown = display_wrapped_to_width(ui, text, &font, color, width);
    ui.add(Label::new(RichText::new(shown).font(font).color(color)).wrap())
}

/// Add a single-line label that truncates logically when needed.
pub fn label_truncated(ui: &mut Ui, text: &str, font: FontId, color: Color32) -> Response {
    let width = (ui.available_width() - 1.0).max(1.0);
    let shown = display_truncated_to_width(ui, text, &font, color, width);
    ui.add(Label::new(RichText::new(shown).font(font).color(color)).truncate())
}

/// Add a simple single-line label with display transformation.
pub fn label_line(ui: &mut Ui, text: &str, font: FontId, color: Color32) -> Response {
    ui.add(Label::new(
        RichText::new(display_text(text)).font(font).color(color),
    ))
}

/// `Painter::text` with display transformation applied to the final line(s).
pub fn paint_text(
    painter: &Painter,
    pos: Pos2,
    anchor: egui::Align2,
    text: &str,
    font: FontId,
    color: Color32,
) {
    painter.text(pos, anchor, display_text(text), font, color);
}

/// Display-transformed text for measured widgets (buttons, chips, pills).
pub fn layout_text(
    painter: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
) -> std::sync::Arc<egui::Galley> {
    painter.layout_no_wrap(display_text(text), font, color)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(chars: &[char]) -> String {
        chars.iter().collect()
    }

    #[test]
    fn empty_and_plain_english_are_unchanged() {
        assert_eq!(display_line(""), "");
        assert_eq!(display_text(""), "");
        assert_eq!(display_line("Hello, world!"), "Hello, world!");
        assert_eq!(
            display_line("Version 1.2.3 (build 45) - test_file.mp4"),
            "Version 1.2.3 (build 45) - test_file.mp4"
        );
        assert_eq!(display_text("Line one\nLine two"), "Line one\nLine two");
        assert!(!contains_rtl("Hello 123 (abc)"));
    }

    #[test]
    fn shapes_arabic_contextual_forms_and_ligatures() {
        // سلام: seen-initial + lam-alef-final + meem-isolated (logical order).
        assert_eq!(
            shape_arabic_line("سلام"),
            sh(&['\u{FEB3}', '\u{FEFC}', '\u{FEE1}'])
        );

        // Visual order reverses the RTL run.
        assert_eq!(
            display_line("سلام"),
            sh(&['\u{FEE1}', '\u{FEFC}', '\u{FEB3}'])
        );

        // لا at the start uses the isolated lam-alef ligature.
        assert_eq!(display_line("لا"), sh(&['\u{FEFB}']));

        // Standalone hamza is isolated and does not join to the following beh.
        assert_eq!(shape_arabic_line("ءب"), sh(&['\u{FE80}', '\u{FE8F}']));

        // Two behs join: initial + final.
        assert_eq!(shape_arabic_line("بب"), sh(&['\u{FE91}', '\u{FE90}']));

        // A transparent fatha keeps the surrounding letters joined and is
        // preserved between them.
        assert_eq!(
            shape_arabic_line("بَت"),
            sh(&['\u{FE91}', '\u{064E}', '\u{FE96}'])
        );
        // Visual reordering keeps the fatha after its base beh instead of
        // reversing it across the base (UAX #9 L3).
        assert_eq!(
            display_line("بَت"),
            sh(&['\u{FE96}', '\u{FE91}', '\u{064E}'])
        );
    }

    #[test]
    fn mixed_arabic_english_numbers_and_punctuation() {
        let visual_marhaba = sh(&['\u{FE8E}', '\u{FE92}', '\u{FEA3}', '\u{FEAE}', '\u{FEE3}']);

        // RTL paragraph: embedded Latin/number run stays LTR on the left while
        // the Arabic run is shaped and reversed on the right.
        assert_eq!(
            display_line("مرحبا world 2024"),
            format!("world 2024 {visual_marhaba}")
        );

        // Parentheses in an RTL run are mirrored for display. The logical
        // string "(مرحبا)" must show "(" on the left and ")" on the right
        // around the visually reversed Arabic run.
        assert_eq!(display_line("(مرحبا)"), format!("({visual_marhaba})"));

        // A trailing English word after the Arabic stays LTR.
        assert_eq!(
            display_line("(مرحبا) test"),
            format!("test ({visual_marhaba})")
        );

        // Filenames and URLs are not reversed word-by-word or character-by-
        // character; their logical content is preserved as one LTR run.
        let visual_mlf = sh(&['\u{FED2}', '\u{FEE0}', '\u{FEE3}']);
        assert_eq!(
            display_line("ملف report-v1.2.3.pdf"),
            format!("report-v1.2.3.pdf {visual_mlf}")
        );
        let visual_rabit = sh(&['\u{FEC2}', '\u{FE91}', '\u{FE8D}', '\u{FEAD}']);
        assert_eq!(
            display_line("رابط https://example.com/a/b?x=1"),
            format!("https://example.com/a/b?x=1 {visual_rabit}")
        );

        // Numbers and punctuation next to Arabic: parentheses around the
        // number stay LTR/pair-correct, and the trailing "!" moves to the
        // left edge of the RTL paragraph.
        let visual_ikhtibar = sh(&[
            '\u{FEAD}', '\u{FE8E}', '\u{FE92}', '\u{FE98}', '\u{FEA7}', '\u{FE8D}',
        ]);
        assert_eq!(
            display_line("اختبار (123)!"),
            format!("!(123) {visual_ikhtibar}")
        );

        // Multiple scripts (Arabic + Latin + Cyrillic + digits + punctuation).
        assert_eq!(
            display_line("مرحبا Привет 42!"),
            format!("!Привет 42 {visual_marhaba}")
        );

        // Parenthesized Arabic word after a number/percent.
        let visual_jadid = sh(&['\u{FEAA}', '\u{FEF3}', '\u{FEAA}', '\u{FE9F}']);
        let visual_sir = sh(&['\u{FEAE}', '\u{FECC}', '\u{FEB3}']);
        assert_eq!(
            display_line("سعر 100% (جديد)"),
            format!("({visual_jadid}) %100 {visual_sir}")
        );
    }

    #[test]
    fn each_line_is_shaped_and_reordered_independently() {
        let shown = display_text("مرحبا\nHello world\nسلام");
        let parts: Vec<&str> = shown.split('\n').collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0], display_line("مرحبا"));
        assert_eq!(parts[1], "Hello world");
        assert_eq!(parts[2], display_line("سلام"));
    }

    #[test]
    fn wrapping_and_truncation_happen_on_logical_text() {
        // Width measured by displayed character count.
        let measure = |s: &str| display_line(s).chars().count() as f32;

        // Wrapping breaks on logical word boundaries; each resulting line is
        // then shaped/reordered independently.
        let lines = wrap_logical_width("مرحبا world", 6.0, measure);
        assert_eq!(lines, vec!["مرحبا".to_string(), "world".to_string()]);
        let displayed: Vec<String> = lines.iter().map(|l| display_line(l)).collect();
        assert_eq!(displayed[0], display_line("مرحبا"));
        assert_eq!(displayed[1], "world");

        // Truncation takes a prefix of the original logical string (never of
        // the already-reversed display string) and appends the ellipsis at the
        // logical end. In RTL display that ellipsis lands at the left edge.
        let truncated = truncate_logical_width("مرحبا بالعالم", 5.0, measure);
        assert_eq!(truncated, "مرحب…");
        let shown = display_line(&truncated);
        assert!(shown.starts_with('…'), "got {shown:?}");
        assert!(shown.ends_with('\u{FEE3}'), "got {shown:?}"); // meem initial

        // Multi-line wrapping keeps explicit newlines as paragraph boundaries
        // and applies bidi/directional shaping per final line.
        let wrapped = wrap_logical_width("مرحبا\nسلام", 4.0, measure);
        assert_eq!(wrapped, vec!["مرحب", "ا", "سلام"]);
        let rendered = wrapped
            .iter()
            .map(|line| display_line(line))
            .collect::<Vec<_>>()
            .join("\n");
        let expected = [display_line("مرحب"), display_line("ا"), display_line("سلام")].join("\n");
        assert_eq!(rendered, expected);
    }

    #[test]
    fn display_text_preserves_newlines_and_crlf() {
        assert_eq!(
            display_text("مرحبا\r\nHello"),
            format!("{}\r\nHello", display_line("مرحبا"))
        );
        assert_eq!(
            display_text("سلام\n\nHello"),
            format!("{}\n\nHello", display_line("سلام"))
        );
    }
}
