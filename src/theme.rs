//! "Calm Graphite" design system: neutral surfaces, one calm blue accent, flat 1px borders.
//!
//! Tokens first, widgets second, string/number formatting last. Views should only
//! ever paint through these helpers so spacing, radii and colours stay consistent.
//!
//! Rules: 4/8/12/16/24/32 spacing, type scale 11 / 12 / 13 / 15 / 20 / 28-32,
//! radii 10 cards · 6 controls · 99 pills, 1px hairline borders, no shadows/glow.

use chrono::{DateTime, Utc};
use eframe::egui;
use egui::epaint::Shadow;
use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, Painter, Pos2, Rect,
    Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

// ---------- palette: neutral graphite + calm blue + green / red for P&L only ----------
pub const BG: Color32 = Color32::from_rgb(13, 14, 17);
pub const SIDEBAR: Color32 = Color32::from_rgb(16, 17, 20);
pub const SURFACE: Color32 = Color32::from_rgb(21, 23, 27);
pub const SURFACE_2: Color32 = Color32::from_rgb(27, 30, 35);
pub const SURFACE_3: Color32 = Color32::from_rgb(35, 39, 46);
pub const FIELD: Color32 = Color32::from_rgb(15, 17, 20);
pub const BORDER: Color32 = Color32::from_rgb(36, 40, 47);
pub const BORDER_HI: Color32 = Color32::from_rgb(54, 60, 70);
pub const TEXT: Color32 = Color32::from_rgb(232, 234, 238);
pub const MUTED: Color32 = Color32::from_rgb(152, 159, 170);
pub const FAINT: Color32 = Color32::from_rgb(122, 129, 140);
pub const GREEN: Color32 = Color32::from_rgb(62, 187, 138);
pub const RED: Color32 = Color32::from_rgb(226, 100, 100);
pub const ACCENT: Color32 = Color32::from_rgb(92, 141, 240);
/// Deeper accent for solid fills (white text stays readable on it).
pub const ACCENT_SOLID: Color32 = Color32::from_rgb(47, 99, 201);
pub const ACCENT_2: Color32 = Color32::from_rgb(116, 160, 245);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(28, 40, 66);
pub const YELLOW: Color32 = Color32::from_rgb(214, 164, 82);
pub const PURPLE: Color32 = Color32::from_rgb(150, 138, 214);

pub const R_CARD: u8 = 10;
pub const R_CTRL: u8 = 6;
pub const R_PILL: u8 = 99;
pub const R_MODAL: u8 = 12;
pub const PAD: f32 = 16.0;

// spacing grid + type scale
pub const SP4: f32 = 4.0;
pub const SP8: f32 = 8.0;
pub const SP12: f32 = 12.0;
pub const SP16: f32 = 16.0;
pub const SP24: f32 = 24.0;
pub const SP32: f32 = 32.0;

pub const T_EYEBROW: f32 = 11.0;
pub const T_META: f32 = 12.0;
pub const T_BODY: f32 = 13.0;
pub const T_CARD: f32 = 15.0;
pub const T_PAGE: f32 = 20.0;

static REDUCE_MOTION: AtomicBool = AtomicBool::new(false);

/// Respect reduced motion: skip fades/slides and snap to the end state.
pub fn set_reduce_motion(on: bool) {
    REDUCE_MOTION.store(on, Ordering::Relaxed);
}
pub fn reduce_motion() -> bool {
    REDUCE_MOTION.load(Ordering::Relaxed)
}

/// Animated bool that snaps when reduced motion is on.
pub fn anim_bool(ctx: &egui::Context, id: egui::Id, value: bool, secs: f32) -> f32 {
    if reduce_motion() {
        if value {
            1.0
        } else {
            0.0
        }
    } else {
        ctx.animate_bool_with_time(id, value, secs)
    }
}

/// Ease-out cubic for entrances (0..1 in → 0..1 out). Snaps when reduced motion is on.
pub fn ease_out(t: f32) -> f32 {
    if reduce_motion() {
        return 1.0;
    }
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Breathing brightness for live status dots (0.55..1.0 over a 2 s cycle).
/// Returns 1.0 when reduced motion is on; only schedules repaints while active.
pub fn pulse(ctx: &egui::Context, active: bool) -> f32 {
    if !active || reduce_motion() {
        return 1.0;
    }
    let t = ctx.input(|i| i.time) as f32;
    ctx.request_repaint_after(std::time::Duration::from_millis(80));
    0.775 + 0.225 * (t * std::f32::consts::PI).sin()
}

pub fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// Blend `fg` over `bg` with alpha 0..1.
pub fn blend(bg: Color32, fg: Color32, alpha: f32) -> Color32 {
    let a = alpha.clamp(0.0, 1.0);
    let r = (bg.r() as f32 * (1.0 - a) + fg.r() as f32 * a).round() as u8;
    let g = (bg.g() as f32 * (1.0 - a) + fg.g() as f32 * a).round() as u8;
    let b = (bg.b() as f32 * (1.0 - a) + fg.b() as f32 * a).round() as u8;
    Color32::from_rgb(r, g, b)
}

// ---------- typography ----------

fn family_medium() -> FontFamily {
    FontFamily::Name(Arc::from("medium"))
}
fn family_bold() -> FontFamily {
    FontFamily::Name(Arc::from("bold"))
}

/// Body text — Ubuntu Regular.
pub fn font_regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
/// UI labels, titles, buttons — Ubuntu Medium.
pub fn font_medium(size: f32) -> FontId {
    FontId::new(size, family_medium())
}
/// Hero numbers and strong display text — Ubuntu Bold.
pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, family_bold())
}
/// Numbers in tables, axes and KPIs — Ubuntu Mono (tabular numerals).
pub fn font_mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// Uppercase eyebrow text with +0.06em tracking.
pub fn tracked(text: &str) -> String {
    let up = text.to_uppercase();
    let mut out = String::with_capacity(up.len() * 2);
    for (i, ch) in up.chars().enumerate() {
        if i > 0 && ch != ' ' {
            out.push('\u{2009}');
        }
        out.push(ch);
    }
    out
}

pub fn currency_symbol(code: &str) -> String {
    match code.trim().to_ascii_uppercase().as_str() {
        "USD" | "AUD" | "CAD" | "NZD" | "SGD" | "HKD" => "$".to_string(),
        "EUR" => "€".to_string(),
        "GBP" => "£".to_string(),
        "JPY" | "CNY" => "¥".to_string(),
        "PKR" => "Rs ".to_string(),
        "INR" => "₹".to_string(),
        other => format!("{other} "),
    }
}

pub fn setup(ctx: &egui::Context) {
    // Embedded fonts (Ubuntu family, already on this PC; full weights give us real hierarchy).
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "traderlog-sans".to_string(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/Ubuntu-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "traderlog-medium".to_string(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/Ubuntu-Medium.ttf"
        ))),
    );
    fonts.font_data.insert(
        "traderlog-bold".to_string(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/Ubuntu-Bold.ttf"
        ))),
    );
    fonts.font_data.insert(
        "traderlog-mono".to_string(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/UbuntuMono-Regular.ttf"
        ))),
    );
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "traderlog-sans".to_string());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .insert(0, "traderlog-mono".to_string());
    fonts
        .families
        .insert(family_medium(), vec!["traderlog-medium".to_string()]);
    fonts
        .families
        .insert(family_bold(), vec!["traderlog-bold".to_string()]);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.all_styles_mut(|style| {
        style.text_styles.insert(egui::TextStyle::Body, font_regular(13.0));
        style.text_styles.insert(egui::TextStyle::Button, font_medium(12.5));
        style.text_styles.insert(egui::TextStyle::Small, font_regular(11.0));
        style.text_styles.insert(egui::TextStyle::Heading, font_medium(20.0));
        style.text_styles.insert(egui::TextStyle::Monospace, font_mono(12.0));
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 6.0);
        style.spacing.interact_size = Vec2::new(36.0, 28.0);
        style.spacing.window_margin = Margin::same(14);
        style.spacing.menu_margin = Margin::same(6);
        let mut scroll = egui::style::ScrollStyle::thin();
        scroll.bar_width = 6.0;
        scroll.floating = false;
        scroll.dormant_background_opacity = 1.0;
        scroll.dormant_handle_opacity = 0.35;
        scroll.active_handle_opacity = 0.75;
        scroll.interact_handle_opacity = 0.85;
        style.spacing.scroll = scroll;

        let mut v = egui::Visuals::dark();
        v.panel_fill = BG;
        v.window_fill = SURFACE_2;
        v.window_stroke = Stroke::new(1.0, BORDER_HI);
        v.window_corner_radius = CornerRadius::same(R_CARD);
        v.menu_corner_radius = CornerRadius::same(R_CARD);
        // Flat surfaces: no drop shadows, borders carry elevation.
        v.window_shadow = Shadow::NONE;
        v.popup_shadow = Shadow::NONE;
        v.extreme_bg_color = FIELD;
        v.faint_bg_color = SURFACE_2;
        v.override_text_color = Some(TEXT);
        v.hyperlink_color = ACCENT;
        v.widgets.noninteractive.bg_fill = SURFACE;
        v.widgets.noninteractive.weak_bg_fill = SURFACE;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.noninteractive.corner_radius = CornerRadius::same(R_CTRL);
        v.widgets.inactive.bg_fill = SURFACE_2;
        v.widgets.inactive.weak_bg_fill = SURFACE_2;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.inactive.corner_radius = CornerRadius::same(R_CTRL);
        v.widgets.hovered.bg_fill = SURFACE_3;
        v.widgets.hovered.weak_bg_fill = SURFACE_3;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER_HI);
        v.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.hovered.corner_radius = CornerRadius::same(R_CTRL);
        v.widgets.active.bg_fill = ACCENT_DIM;
        v.widgets.active.weak_bg_fill = ACCENT_DIM;
        v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
        v.widgets.active.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.active.corner_radius = CornerRadius::same(R_CTRL);
        v.widgets.open.bg_fill = SURFACE_3;
        v.widgets.open.weak_bg_fill = SURFACE_3;
        v.widgets.open.bg_stroke = Stroke::new(1.0, BORDER_HI);
        v.widgets.open.fg_stroke = Stroke::new(1.0, TEXT);
        v.widgets.open.corner_radius = CornerRadius::same(R_CTRL);
        v.selection.bg_fill = ACCENT_DIM;
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.text_cursor.stroke = Stroke::new(1.5, ACCENT);
        style.visuals = v;
    });
}

// ---------- icons (one 16px stroke set, 1.6px weight) ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Dashboard,
    Trades,
    Journal,
    Reports,
    Accounts,
    Settings,
    Search,
    Plus,
    Close,
    Check,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    Copy,
    Eye,
    EyeOff,
    Trash,
    Edit,
    Sync,
    Shield,
    Wallet,
    Calendar,
    Clock,
    Warning,
    ArrowRight,
    Download,
    Spark,
    Info,
    Refresh,
    Filter,
}

/// Paint a 16px stroke icon centered at `c`.
pub fn icon(p: &Painter, c: Pos2, kind: Icon, color: Color32) {
    let s = Stroke::new(1.6, color);
    let seg = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment([Pos2::new(c.x + a.0, c.y + a.1), Pos2::new(c.x + b.0, c.y + b.1)], s);
    };
    match kind {
        Icon::Dashboard => {
            for (dx, dy) in [(-5.5, -5.5), (1.5, -5.5), (-5.5, 1.5), (1.5, 1.5)] {
                let r = Rect::from_min_size(Pos2::new(c.x + dx, c.y + dy), Vec2::new(4.0, 4.0));
                p.rect_stroke(r, CornerRadius::same(1), s, StrokeKind::Inside);
            }
        }
        Icon::Trades => {
            for dy in [-5.0, 0.0, 5.0] {
                seg((-6.0, dy), (6.0, dy));
            }
            seg((-6.0, -5.0), (-6.0, -5.0));
        }
        Icon::Journal => {
            let r = Rect::from_center_size(c, Vec2::new(12.0, 13.0));
            p.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Inside);
            seg((-3.5, -2.0), (3.5, -2.0));
            seg((-3.5, 2.0), (3.5, 2.0));
        }
        Icon::Reports => {
            seg((-5.0, 5.5), (-5.0, 1.0));
            seg((0.0, 5.5), (0.0, -5.5));
            seg((5.0, 5.5), (5.0, -2.0));
        }
        Icon::Accounts => {
            seg((-6.0, 1.5), (-6.0, 5.5));
            seg((-6.0, 5.5), (6.0, 5.5));
            seg((6.0, 5.5), (6.0, 1.5));
            seg((0.0, -6.0), (0.0, 2.0));
            seg((-3.0, -1.0), (0.0, 2.0));
            seg((3.0, -1.0), (0.0, 2.0));
        }
        Icon::Settings => {
            seg((-6.0, -3.5), (6.0, -3.5));
            p.circle_filled(Pos2::new(c.x - 2.0, c.y - 3.5), 2.1, color);
            seg((-6.0, 3.5), (6.0, 3.5));
            p.circle_filled(Pos2::new(c.x + 2.5, c.y + 3.5), 2.1, color);
        }
        Icon::Search => {
            p.circle_stroke(Pos2::new(c.x - 1.5, c.y - 1.5), 4.5, s);
            seg((2.0, 2.0), (6.0, 6.0));
        }
        Icon::Plus => {
            seg((-5.5, 0.0), (5.5, 0.0));
            seg((0.0, -5.5), (0.0, 5.5));
        }
        Icon::Close => {
            seg((-4.0, -4.0), (4.0, 4.0));
            seg((4.0, -4.0), (-4.0, 4.0));
        }
        Icon::Check => {
            seg((-5.0, 0.2), (-1.4, 3.8));
            seg((-1.4, 3.8), (5.0, -3.6));
        }
        Icon::ChevronDown => {
            seg((-4.0, -1.8), (0.0, 2.2));
            seg((0.0, 2.2), (4.0, -1.8));
        }
        Icon::ChevronLeft => {
            seg((1.8, -4.0), (-2.2, 0.0));
            seg((-2.2, 0.0), (1.8, 4.0));
        }
        Icon::ChevronRight => {
            seg((-1.8, -4.0), (2.2, 0.0));
            seg((2.2, 0.0), (-1.8, 4.0));
        }
        Icon::Copy => {
            let r1 = Rect::from_min_size(Pos2::new(c.x - 5.5, c.y - 5.5), Vec2::new(8.5, 8.5));
            p.rect_stroke(r1, CornerRadius::same(1), s, StrokeKind::Inside);
            seg((2.0, -2.0), (5.5, -2.0));
            seg((5.5, -2.0), (5.5, 5.5));
            seg((5.5, 5.5), (-2.0, 5.5));
            seg((-2.0, 5.5), (-2.0, 2.0));
        }
        Icon::Eye => {
            let pts: Vec<Pos2> = (-6..=6)
                .map(|i| {
                    let x = i as f32 * 0.9;
                    let y = -(2.8 - (x * x) / 13.0);
                    Pos2::new(c.x + x, c.y + y)
                })
                .collect();
            p.add(Shape::line(pts.clone(), s));
            let low: Vec<Pos2> = pts.iter().rev().map(|q| Pos2::new(q.x, c.y + (c.y - q.y))).collect();
            p.add(Shape::line(low, s));
            p.circle_stroke(c, 2.0, s);
        }
        Icon::EyeOff => {
            seg((-6.0, 0.0), (6.0, 0.0));
            seg((-4.0, -4.0), (4.0, 4.0));
            seg((-6.0, 5.5), (6.0, -5.5));
        }
        Icon::Trash => {
            seg((-5.0, -3.5), (5.0, -3.5));
            seg((-1.8, -3.5), (-1.8, -5.5));
            seg((1.8, -3.5), (1.8, -5.5));
            seg((-1.8, -5.5), (1.8, -5.5));
            seg((-3.8, -3.5), (-3.2, 5.5));
            seg((3.8, -3.5), (3.2, 5.5));
            seg((-3.2, 5.5), (3.2, 5.5));
        }
        Icon::Edit => {
            seg((-5.5, 5.5), (-4.8, 2.4));
            seg((-4.8, 2.4), (3.6, -6.0));
            seg((3.6, -6.0), (5.8, -3.8));
            seg((5.8, -3.8), (-2.6, 4.8));
            seg((-2.6, 4.8), (-5.5, 5.5));
        }
        Icon::Sync => {
            let r = 5.2;
            let a0 = -0.55f32;
            let a1 = 2.4f32;
            let arc = |start: f32, end: f32| -> Vec<Pos2> {
                let n = 14;
                (0..=n)
                    .map(|i| {
                        let a = start + (end - start) * i as f32 / n as f32;
                        Pos2::new(c.x + r * a.cos(), c.y + r * a.sin())
                    })
                    .collect()
            };
            p.add(Shape::line(arc(a0, a1), s));
            let tip = Pos2::new(c.x + r * a1.cos(), c.y + r * a1.sin());
            p.line_segment([tip, Pos2::new(tip.x - 3.6, tip.y + 0.4)], s);
            p.add(Shape::line(arc(a0 + std::f32::consts::PI, a1 + std::f32::consts::PI), s));
            let tip2 = Pos2::new(c.x + r * (a1 + std::f32::consts::PI).cos(), c.y + r * (a1 + std::f32::consts::PI).sin());
            p.line_segment([tip2, Pos2::new(tip2.x + 3.6, tip2.y - 0.4)], s);
        }
        Icon::Shield => {
            let pts = vec![
                Pos2::new(c.x, c.y - 6.5),
                Pos2::new(c.x + 5.0, c.y - 4.2),
                Pos2::new(c.x + 5.0, c.y + 1.0),
                Pos2::new(c.x, c.y + 6.2),
                Pos2::new(c.x - 5.0, c.y + 1.0),
                Pos2::new(c.x - 5.0, c.y - 4.2),
                Pos2::new(c.x, c.y - 6.5),
            ];
            p.add(Shape::line(pts, s));
        }
        Icon::Wallet => {
            let r = Rect::from_center_size(c, Vec2::new(13.0, 10.0));
            p.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Inside);
            seg((1.5, -1.2), (6.5, -1.2));
            p.circle_filled(Pos2::new(c.x + 4.3, c.y), 1.1, color);
        }
        Icon::Calendar => {
            let r = Rect::from_center_size(Pos2::new(c.x, c.y + 0.8), Vec2::new(12.0, 11.0));
            p.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Inside);
            seg((-4.5, -5.8), (-4.5, -3.4));
            seg((4.5, -5.8), (4.5, -3.4));
            seg((-6.0, -1.8), (6.0, -1.8));
        }
        Icon::Clock => {
            p.circle_stroke(c, 5.8, s);
            seg((0.0, -3.6), (0.0, 0.2));
            seg((0.0, 0.2), (2.8, 1.6));
        }
        Icon::Warning => {
            let pts = vec![
                Pos2::new(c.x, c.y - 6.0),
                Pos2::new(c.x + 6.0, c.y + 5.2),
                Pos2::new(c.x - 6.0, c.y + 5.2),
                Pos2::new(c.x, c.y - 6.0),
            ];
            p.add(Shape::line(pts, s));
            seg((0.0, -2.0), (0.0, 1.6));
            p.circle_filled(Pos2::new(c.x, c.y + 3.4), 0.85, color);
        }
        Icon::ArrowRight => {
            seg((-5.5, 0.0), (5.5, 0.0));
            seg((1.5, -4.0), (5.5, 0.0));
            seg((5.5, 0.0), (1.5, 4.0));
        }
        Icon::Download => {
            seg((0.0, -5.5), (0.0, 2.0));
            seg((-3.0, -1.0), (0.0, 2.0));
            seg((3.0, -1.0), (0.0, 2.0));
            seg((-5.5, 4.6), (5.5, 4.6));
        }
        Icon::Spark => {
            seg((0.0, -6.0), (0.0, 6.0));
            seg((-6.0, 0.0), (6.0, 0.0));
            seg((-3.6, -3.6), (3.6, 3.6));
            seg((3.6, -3.6), (-3.6, 3.6));
        }
        Icon::Info => {
            p.circle_stroke(c, 5.8, s);
            seg((0.0, -3.4), (0.0, -2.6));
            seg((0.0, -0.8), (0.0, 3.4));
        }
        Icon::Refresh => {
            let r = 5.0;
            let arc = |a0: f32, a1: f32| -> Vec<Pos2> {
                (0..=12)
                    .map(|i| {
                        let a = a0 + (a1 - a0) * i as f32 / 12.0;
                        Pos2::new(c.x + r * a.cos(), c.y + r * a.sin())
                    })
                    .collect()
            };
            p.add(Shape::line(arc(-0.4, 3.6), s));
            p.add(Shape::line(arc(3.6 - 0.4 + std::f32::consts::PI, 3.6 + std::f32::consts::PI), s));
            let tip = Pos2::new(c.x + r * (-0.4f32).cos(), c.y + r * (-0.4f32).sin());
            p.line_segment([tip, Pos2::new(tip.x - 3.0, tip.y + 2.2)], s);
            let tip2 = Pos2::new(c.x + r * (3.6f32 - 0.4 + std::f32::consts::PI).cos(), c.y + r * (3.6f32 - 0.4 + std::f32::consts::PI).sin());
            p.line_segment([tip2, Pos2::new(tip2.x + 3.0, tip2.y - 2.2)], s);
        }
        Icon::Filter => {
            seg((-6.0, -4.5), (6.0, -4.5));
            seg((6.0, -4.5), (1.6, 0.6));
            seg((1.6, 0.6), (1.6, 5.2));
            seg((1.6, 5.2), (-1.6, 3.8));
            seg((-1.6, 3.8), (-1.6, 0.6));
            seg((-1.6, 0.6), (-6.0, -4.5));
        }
    }
}

// ---------- surfaces ----------

pub fn card_frame() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(R_CARD))
        .inner_margin(Margin::same(PAD as i8))
}

/// Card panel whose outer width is exactly `width`.
pub fn card_col<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let inner_w = (width - PAD * 2.0).max(1.0);
    card_frame()
        .show(ui, |ui| {
            ui.set_width(inner_w);
            ui.vertical(|ui| {
                ui.set_width(inner_w);
                add(ui)
            })
            .inner
        })
        .inner
}

/// Card panel whose outer size is exactly `width` x `height`.
pub fn card_col_h<R>(ui: &mut Ui, width: f32, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let inner_w = (width - PAD * 2.0).max(1.0);
    let inner_h = (height - PAD * 2.0).max(1.0);
    card_frame()
        .show(ui, |ui| {
            ui.set_width(inner_w);
            ui.set_height(inner_h);
            ui.vertical(|ui| {
                ui.set_width(inner_w);
                ui.set_height(inner_h);
                add(ui)
            })
            .inner
        })
        .inner
}

/// Flat modal styled per the design system: 65% BG scrim, 1px border, radius 12.
pub fn modal(id: &str) -> egui::Modal {
    egui::Modal::new(egui::Id::unique(id))
        .backdrop_color(with_alpha(BG, 166))
        .frame(
            Frame::new()
                .fill(SURFACE_2)
                .stroke(Stroke::new(1.0, BORDER_HI))
                .corner_radius(CornerRadius::same(R_MODAL))
                .inner_margin(Margin::same(24)),
        )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Confirm {
    None,
    Confirmed,
    Cancelled,
}

/// Shared confirm dialog. Esc cancels; the buttons confirm or cancel.
pub fn confirm_modal(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    body: &str,
    confirm_label: &str,
    destructive: bool,
) -> Confirm {
    let mut out = Confirm::None;
    modal(id).show(ctx, |ui| {
        ui.set_width(408.0);
        ui.spacing_mut().item_spacing.y = 10.0;
        ui.label(RichText::new(title).font(font_medium(17.0)).color(TEXT));
        ui.add(egui::Label::new(RichText::new(body).font(font_regular(13.0)).color(MUTED)).wrap());
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let confirm = if destructive {
                    danger_button_sized(ui, confirm_label, 150.0, 34.0, true)
                } else {
                    primary_button_sized(ui, confirm_label, 130.0, 34.0, true)
                };
                if confirm.clicked() {
                    out = Confirm::Confirmed;
                }
                if soft_button(ui, "Cancel", MUTED).clicked() {
                    out = Confirm::Cancelled;
                }
            });
        });
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        out = Confirm::Cancelled;
    }
    out
}

// ---------- text fitting ----------

/// Largest font size <= `desired` (and >= `min`) at which `text` fits in `max_w`.
pub fn fit_size(p: &Painter, text: &str, font: impl Fn(f32) -> FontId, max_w: f32, desired: f32, min: f32) -> f32 {
    if text.is_empty() || max_w <= 1.0 {
        return desired;
    }
    let g = p.layout_no_wrap(text.to_string(), font(desired), Color32::WHITE);
    let w = g.size().x;
    if w <= max_w {
        desired
    } else {
        (desired * (max_w / w)).clamp(min, desired)
    }
}

/// Truncate `text` with an ellipsis so it fits `max_w` at the given font.
pub fn fit_text(p: &Painter, text: &str, font: FontId, max_w: f32) -> String {
    if text.is_empty() || p.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE).size().x <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let mut s: String = chars[..mid].iter().collect();
        s.push('…');
        if p.layout_no_wrap(s, font.clone(), Color32::WHITE).size().x <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 {
        String::new()
    } else {
        let mut s: String = chars[..lo].iter().collect();
        s.push('…');
        s
    }
}

// ---------- labels ----------

/// Small uppercase eyebrow label with +0.06em tracking.
pub fn eyebrow(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(tracked(text)).font(font_medium(T_EYEBROW)).color(FAINT));
}

/// Card / section title (15px).
pub fn section_title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(font_medium(T_CARD)).color(TEXT));
}

/// Standard page header: eyebrow + 20px title + one-line helper, actions on the right.
pub fn page_header(
    ui: &mut Ui,
    eyebrow_text: &str,
    title: &str,
    subtitle: &str,
    right: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(
                RichText::new(tracked(eyebrow_text))
                    .font(font_medium(T_EYEBROW))
                    .color(FAINT),
            );
            ui.label(RichText::new(title).font(font_medium(T_PAGE)).color(TEXT));
            if !subtitle.is_empty() {
                ui.label(RichText::new(subtitle).font(font_regular(T_META)).color(MUTED));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            right(ui);
        });
    });
}

pub fn hline(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(0), BORDER);
}

// ---------- buttons & inputs ----------

/// Lay text out with a placeholder colour so callers can recolour on paint via the
/// `fallback_color` argument of `Painter::galley`.
fn text_galley(ui: &Ui, text: &str, font: FontId, _color: Color32) -> Arc<egui::Galley> {
    ui.painter().layout_no_wrap(text.to_string(), font, Color32::PLACEHOLDER)
}

fn focus_ring(p: &Painter, rect: Rect, radius: CornerRadius) {
    p.rect_stroke(
        rect.expand(1.5),
        radius,
        Stroke::new(2.0, with_alpha(ACCENT, 118)),
        StrokeKind::Outside,
    );
}

#[derive(Clone, Copy)]
enum BtnKind {
    Primary,
    Soft(Color32),
    Danger,
    Ghost,
}

fn paint_button(
    ui: &mut Ui,
    text: &str,
    kind: BtnKind,
    width: Option<f32>,
    height: f32,
    enabled: bool,
) -> Response {
    let fs = if height >= 34.0 { 13.0 } else if height <= 28.0 { 12.0 } else { 12.5 };
    let galley = text_galley(ui, text, font_medium(fs), TEXT);
    let w = width.unwrap_or((galley.size().x + 28.0).max(72.0));
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(w, height),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    let hover = if enabled {
        anim_bool(ui.ctx(), resp.id.with("hov"), resp.hovered(), 0.12)
    } else {
        0.0
    };
    let down = enabled && resp.is_pointer_button_down_on();
    let p = ui.painter_at(rect);
    let radius = CornerRadius::same(R_CTRL);
    let fade = |c: Color32| -> Color32 { if enabled { c } else { with_alpha(c, 110) } };
    match kind {
        BtnKind::Primary => {
            let base = blend(ACCENT_SOLID, Color32::WHITE, if enabled { 0.05 + 0.07 * hover } else { 0.0 });
            let fill = if down { blend(base, Color32::BLACK, 0.14) } else { base };
            p.rect_filled(rect, radius, fade(fill));
            p.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0, fade(blend(ACCENT_SOLID, Color32::WHITE, 0.16 + 0.10 * hover))),
                StrokeKind::Inside,
            );
            let g = text_galley(ui, text, font_medium(fs), TEXT);
            p.galley(
                Pos2::new(rect.center().x - g.size().x / 2.0, rect.center().y - g.size().y / 2.0),
                g,
                if enabled { Color32::from_rgb(244, 246, 250) } else { with_alpha(TEXT, 120) },
            );
        }
        BtnKind::Soft(color) => {
            let fill = if enabled {
                blend(SURFACE_2, SURFACE_3, hover)
            } else {
                SURFACE_2
            };
            p.rect_filled(rect, radius, fill);
            p.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0, if enabled { blend(BORDER, BORDER_HI, hover) } else { BORDER }),
                StrokeKind::Inside,
            );
            let col = fade(if enabled { blend(color, Color32::WHITE, 0.12 * hover) } else { color });
            let g = text_galley(ui, text, font_medium(fs), col);
            p.galley(
                Pos2::new(rect.center().x - g.size().x / 2.0, rect.center().y - g.size().y / 2.0),
                g,
                col,
            );
        }
        BtnKind::Danger => {
            let base = blend(RED, Color32::WHITE, if enabled { 0.04 + 0.08 * hover } else { 0.0 });
            let fill = if down { blend(base, Color32::BLACK, 0.14) } else { base };
            p.rect_filled(rect, radius, fade(fill));
            p.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0, fade(blend(RED, Color32::WHITE, 0.14))),
                StrokeKind::Inside,
            );
            let g = text_galley(ui, text, font_medium(fs), TEXT);
            let col = if enabled { Color32::from_rgb(26, 10, 10) } else { with_alpha(Color32::from_rgb(26, 10, 10), 140) };
            p.galley(
                Pos2::new(rect.center().x - g.size().x / 2.0, rect.center().y - g.size().y / 2.0),
                g,
                col,
            );
        }
        BtnKind::Ghost => {
            if hover > 0.01 && enabled {
                p.rect_filled(rect, radius, blend(SURFACE, SURFACE_2, hover));
            }
            let col = if enabled { blend(MUTED, TEXT, hover) } else { with_alpha(MUTED, 110) };
            let g = text_galley(ui, text, font_medium(fs), col);
            p.galley(
                Pos2::new(rect.center().x - g.size().x / 2.0, rect.center().y - g.size().y / 2.0),
                g,
                col,
            );
        }
    }
    if enabled && resp.has_focus() {
        focus_ring(&p, rect, radius);
    }
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Solid accent button (34px).
pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    paint_button(ui, text, BtnKind::Primary, None, 34.0, true)
}

/// Fixed-width primary button (modals, forms).
pub fn primary_button_sized(ui: &mut Ui, text: &str, width: f32, height: f32, enabled: bool) -> Response {
    paint_button(ui, text, BtnKind::Primary, Some(width), height, enabled)
}

/// Disabled primary button with a breathing dot, used while a connect is in flight.
pub fn primary_button_loading(ui: &mut Ui, text: &str, width: f32, height: f32) -> Response {
    let resp = paint_button(ui, text, BtnKind::Primary, Some(width), height, false);
    let k = pulse(ui.ctx(), true);
    let p = ui.painter_at(resp.rect);
    let g = p.layout_no_wrap(text.to_string(), font_medium(13.0), Color32::PLACEHOLDER);
    let cx = resp.rect.center().x - g.size().x / 2.0;
    let dot = Pos2::new(cx - 12.0, resp.rect.center().y);
    p.circle_filled(dot, 2.8, with_alpha(Color32::from_rgb(244, 246, 250), (110.0 + 130.0 * k) as u8));
    resp
}

/// Subtle tinted outlined button (30px).
pub fn soft_button(ui: &mut Ui, text: &str, color: Color32) -> Response {
    paint_button(ui, text, BtnKind::Soft(color), None, 30.0, true)
}

pub fn soft_button_sized(ui: &mut Ui, text: &str, color: Color32, width: f32, height: f32, enabled: bool) -> Response {
    paint_button(ui, text, BtnKind::Soft(color), Some(width), height, enabled)
}

/// Compact tinted button for inline actions (28px).
pub fn small_button(ui: &mut Ui, text: &str, color: Color32) -> Response {
    paint_button(ui, text, BtnKind::Soft(color), None, 28.0, true)
}

/// Solid red destructive button (32px).
pub fn danger_button(ui: &mut Ui, text: &str) -> Response {
    paint_button(ui, text, BtnKind::Danger, None, 32.0, true)
}

pub fn danger_button_sized(ui: &mut Ui, text: &str, width: f32, height: f32, enabled: bool) -> Response {
    paint_button(ui, text, BtnKind::Danger, Some(width), height, enabled)
}

/// Text-only quiet button.
pub fn ghost_button(ui: &mut Ui, text: &str) -> Response {
    paint_button(ui, text, BtnKind::Ghost, None, 28.0, true)
}

/// Flat toggle chip for filters.
pub fn chip(ui: &mut Ui, text: &str, selected: bool, accent: Color32) -> Response {
    let font = font_medium(12.0);
    let galley = text_galley(ui, text, font, TEXT);
    let w = (galley.size().x + 22.0).max(36.0);
    chip_sized(ui, text, selected, accent, w)
}

/// Like `chip`, but fills an exact width (used for grid-aligned mood pills).
pub fn chip_sized(ui: &mut Ui, text: &str, selected: bool, accent: Color32, width: f32) -> Response {
    let font = font_medium(12.0);
    let galley = text_galley(ui, text, font, TEXT);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::click());
    let hover = anim_bool(ui.ctx(), resp.id.with("ch"), resp.hovered(), 0.12);
    let on = anim_bool(ui.ctx(), resp.id.with("on"), selected, 0.14);
    let p = ui.painter_at(rect);
    let radius = CornerRadius::same(R_CTRL);
    let rest_fill = blend(SURFACE, SURFACE_2, hover);
    let rest_stroke = blend(BORDER, BORDER_HI, hover);
    let rest_fg = blend(MUTED, TEXT, hover);
    let fill = blend(rest_fill, blend(SURFACE_2, accent, 0.18), on);
    let stroke = blend(rest_stroke, blend(BORDER, accent, 0.55), on);
    let fg = blend(rest_fg, TEXT, on);
    p.rect_filled(rect, radius, fill);
    p.rect_stroke(rect, radius, Stroke::new(1.0, stroke), StrokeKind::Inside);
    p.galley(
        Pos2::new(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        fg,
    );
    if resp.has_focus() {
        focus_ring(&p, rect, radius);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Segmented control. Returns the index clicked this frame.
pub fn segmented(ui: &mut Ui, items: &[(&str, bool)]) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    let font = font_medium(12.0);
    let galleys: Vec<_> = items
        .iter()
        .map(|(t, _)| text_galley(ui, t, font.clone(), TEXT))
        .collect();
    let pad_x = 11.0;
    let gap = 2.0;
    let h = 26.0;
    let total_w: f32 = galleys.iter().map(|g| g.size().x + pad_x * 2.0).sum::<f32>()
        + gap * (items.len().saturating_sub(1)) as f32
        + 6.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, h + 6.0), Sense::hover());
    let p = ui.painter_at(rect);
    let outer = CornerRadius::same(R_CTRL);
    p.rect_filled(rect, outer, FIELD);
    p.rect_stroke(rect, outer, Stroke::new(1.0, BORDER), StrokeKind::Inside);

    let mut x = rect.left() + 3.0;
    let mut clicked = None;
    for (i, (text, selected)) in items.iter().enumerate() {
        let w = galleys[i].size().x + pad_x * 2.0;
        let r = Rect::from_min_size(Pos2::new(x, rect.top() + 3.0), Vec2::new(w, h));
        let resp = ui.interact(r, ui.scope_id().with(("seg", i, text)), Sense::click());
        let hover = anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
        let on = anim_bool(ui.ctx(), resp.id.with("on"), *selected, 0.16);
        let rest = blend(FIELD, SURFACE_2, hover * 0.9);
        let fill = blend(rest, blend(SURFACE_2, ACCENT, 0.18), on);
        let stroke = blend(FIELD, blend(BORDER_HI, ACCENT, 0.25), on);
        p.rect_filled(r, CornerRadius::same(5), fill);
        p.rect_stroke(
            r,
            CornerRadius::same(5),
            Stroke::new(1.0, stroke),
            StrokeKind::Inside,
        );
        if resp.has_focus() {
            focus_ring(&p, r, CornerRadius::same(5));
        }
        let col = blend(blend(MUTED, TEXT, hover), TEXT, on);
        let g = galleys[i].clone();
        p.galley(
            Pos2::new(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0),
            g,
            col,
        );
        if resp.clicked() {
            clicked = Some(i);
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        x += w + gap;
    }
    clicked
}

fn field_frame() -> Frame {
    Frame::new()
        .fill(FIELD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(R_CTRL))
        .inner_margin(Margin::symmetric(10, 7))
}

/// Input frame that turns red for field-level validation errors.
fn field_frame_state(invalid: bool) -> Frame {
    let f = field_frame();
    if invalid {
        f.stroke(Stroke::new(1.0, blend(BORDER, RED, 0.85)))
    } else {
        f
    }
}

/// Styled single-line input with consistent focus ring.
pub fn text_field(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> Response {
    text_field_state(ui, value, hint, width, false)
}

/// Single-line input with an optional invalid (red border) state.
pub fn text_field_state(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    invalid: bool,
) -> Response {
    let resp = ui.add(
        egui::TextEdit::singleline(value)
            .frame(field_frame_state(invalid))
            .hint_text(RichText::new(hint).font(font_regular(12.5)).color(FAINT))
            .font(font_regular(13.0))
            .text_color(TEXT)
            .desired_width(width),
    );
    paint_focus_ring(ui, &resp);
    resp
}

/// Larger single-line input for the journal title.
pub fn text_field_title(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> Response {
    let resp = ui.add(
        egui::TextEdit::singleline(value)
            .frame(
                Frame::new()
                    .fill(FIELD)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(CornerRadius::same(R_CTRL))
                    .inner_margin(Margin::symmetric(12, 9)),
            )
            .hint_text(RichText::new(hint).font(font_medium(15.0)).color(FAINT))
            .font(font_medium(15.0))
            .text_color(TEXT)
            .desired_width(width),
    );
    paint_focus_ring(ui, &resp);
    resp
}

/// Styled single-line password input (masked characters).
pub fn password_field(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> Response {
    password_field_state(ui, value, hint, width, false)
}

/// Password input with an optional invalid (red border) state.
pub fn password_field_state(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    invalid: bool,
) -> Response {
    let resp = ui.add(
        egui::TextEdit::singleline(value)
            .password(true)
            .frame(field_frame_state(invalid))
            .hint_text(RichText::new(hint).font(font_regular(12.5)).color(FAINT))
            .font(font_regular(13.0))
            .text_color(TEXT)
            .desired_width(width),
    );
    paint_focus_ring(ui, &resp);
    resp
}

/// Password field with a show/hide toggle on the right.
pub fn password_field_toggle(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    show: &mut bool,
) -> Response {
    password_field_toggle_state(ui, value, hint, width, show, false)
}

/// Password field + show/hide toggle with an optional invalid state.
pub fn password_field_toggle_state(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    show: &mut bool,
    invalid: bool,
) -> Response {
    let mut resp = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let fw = (width - 62.0).max(80.0);
        let r = if *show {
            text_field_state(ui, value, hint, fw, invalid)
        } else {
            password_field_state(ui, value, hint, fw, invalid)
        };
        let label = if *show { "Hide" } else { "Show" };
        let btn = paint_button(ui, label, BtnKind::Ghost, Some(56.0), 32.0, true)
            .on_hover_text(if *show { "Hide password" } else { "Show password" });
        if btn.clicked() {
            *show = !*show;
        }
        resp = Some(r);
    });
    resp.unwrap_or_else(|| ui.interact(Rect::NOTHING, ui.scope_id().with("pw-none"), Sense::hover()))
}

/// Styled multi-line input.
pub fn text_area(ui: &mut Ui, value: &mut String, hint: &str, rows: usize) -> Response {
    let resp = ui.add(
        egui::TextEdit::multiline(value)
            .frame(field_frame())
            .hint_text(RichText::new(hint).font(font_regular(13.0)).color(FAINT))
            .font(font_regular(13.0))
            .text_color(TEXT)
            .desired_rows(rows)
            .desired_width(f32::INFINITY),
    );
    paint_focus_ring(ui, &resp);
    resp
}

fn paint_focus_ring(ui: &Ui, resp: &Response) {
    if resp.has_focus() {
        ui.painter().rect_stroke(
            resp.rect.expand(1.0),
            CornerRadius::same(R_CTRL),
            Stroke::new(2.0, with_alpha(ACCENT, 118)),
            StrokeKind::Outside,
        );
    } else if resp.hovered() {
        ui.painter().rect_stroke(
            resp.rect,
            CornerRadius::same(R_CTRL),
            Stroke::new(1.0, BORDER_HI),
            StrokeKind::Inside,
        );
    }
}

/// Custom animated checkbox row.
pub fn checkbox(ui: &mut Ui, checked: &mut bool, label: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
    if resp.clicked() {
        *checked = !*checked;
    }
    let box_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 10.0, rect.center().y),
        Vec2::new(16.0, 16.0),
    );
    let p = ui.painter_at(rect);
    let hover = anim_bool(ui.ctx(), resp.id.with("hov"), resp.hovered(), 0.12);
    let t = anim_bool(ui.ctx(), resp.id.with("on"), *checked, 0.14);
    let fill = blend(FIELD, ACCENT_SOLID, t);
    let stroke = blend(blend(BORDER_HI, ACCENT, t), Color32::WHITE, 0.10 * hover);
    p.rect_filled(box_rect, CornerRadius::same(4), fill);
    p.rect_stroke(box_rect, CornerRadius::same(4), Stroke::new(1.2, stroke), StrokeKind::Inside);
    if t > 0.01 {
        let a = (t * 255.0) as u8;
        let s = Stroke::new(2.1, with_alpha(Color32::WHITE, a));
        let c = box_rect.center();
        let p1 = Pos2::new(c.x - 4.0, c.y + 0.2);
        let p2 = Pos2::new(c.x - 1.2, c.y + 3.0);
        let p3 = Pos2::new(c.x + 4.4, c.y - 3.0);
        p.line_segment([p1, p2], s);
        p.line_segment([p2, p3], s);
    }
    p.text(
        Pos2::new(rect.left() + 28.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font_regular(13.0),
        if *checked { TEXT } else { blend(MUTED, TEXT, 0.35) },
    );
    if resp.has_focus() {
        focus_ring(&p, box_rect.expand(1.0), CornerRadius::same(4));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn star_points(c: Pos2, r: f32) -> Vec<Pos2> {
    let mut pts = Vec::with_capacity(10);
    let inner = r * 0.44;
    for i in 0..10 {
        let ang = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        let rad = if i % 2 == 0 { r } else { inner };
        pts.push(Pos2::new(c.x + rad * ang.cos(), c.y + rad * ang.sin()));
    }
    pts
}

/// Five painted stars. Returns true when the rating changed.
pub fn star_rating(ui: &mut Ui, rating: &mut i32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(5.0 * 24.0, 26.0), Sense::click());
    let hover_idx = resp.hover_pos().map(|m| {
        let rel = ((m.x - rect.left()) / 24.0).floor() as i32;
        rel.clamp(0, 4) + 1
    });
    let mut changed = false;
    let p = ui.painter_at(rect);
    for i in 1..=5i32 {
        let c = Pos2::new(rect.left() + (i as f32 - 0.5) * 24.0, rect.center().y);
        let active = match hover_idx {
            Some(h) => i <= h,
            None => i <= *rating,
        };
        let pts = star_points(c, 9.0);
        if active {
            let fill = if hover_idx.is_some() && i > *rating {
                blend(YELLOW, Color32::WHITE, 0.25)
            } else {
                YELLOW
            };
            for k in 0..10 {
                p.add(Shape::convex_polygon(
                    vec![c, pts[k], pts[(k + 1) % 10]],
                    fill,
                    Stroke::NONE,
                ));
            }
        } else {
            let mut outline = pts.clone();
            outline.push(pts[0]);
            p.add(Shape::line(outline, Stroke::new(1.3, BORDER_HI)));
        }
    }
    if resp.clicked() {
        if let Some(idx) = hover_idx {
            let new_val = if *rating == idx { 0 } else { idx };
            if new_val != *rating {
                *rating = new_val;
                changed = true;
            }
        }
    }
    if resp.has_focus() {
        focus_ring(&p, rect, CornerRadius::same(R_CTRL));
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    changed
}

/// Small painted chevron button (calendar prev / next).
pub fn chevron_button(ui: &mut Ui, left: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), Sense::click());
    let p = ui.painter_at(rect);
    let hover = anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    p.rect_filled(rect, CornerRadius::same(R_CTRL), blend(SURFACE_2, SURFACE_3, hover));
    p.rect_stroke(
        rect,
        CornerRadius::same(R_CTRL),
        Stroke::new(1.0, blend(BORDER, BORDER_HI, hover)),
        StrokeKind::Inside,
    );
    let c = rect.center();
    icon(&p, c, if left { Icon::ChevronLeft } else { Icon::ChevronRight }, blend(MUTED, TEXT, hover));
    if resp.has_focus() {
        focus_ring(&p, rect, CornerRadius::same(R_CTRL));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Round icon-only close button with painted X.
pub fn close_button(ui: &mut Ui) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), Sense::click());
    let p = ui.painter_at(rect);
    let hover = anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    p.rect_filled(rect, CornerRadius::same(R_CTRL), blend(SURFACE_2, SURFACE_3, hover));
    p.rect_stroke(
        rect,
        CornerRadius::same(R_CTRL),
        Stroke::new(1.0, blend(BORDER, BORDER_HI, hover)),
        StrokeKind::Inside,
    );
    icon(&p, rect.center(), Icon::Close, blend(MUTED, TEXT, hover));
    if resp.has_focus() {
        focus_ring(&p, rect, CornerRadius::same(R_CTRL));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Compact stat row: label left, monospace value right.
pub fn stat_line(ui: &mut Ui, label: &str, value: &str, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
    let p = ui.painter_at(rect);
    let lbl = fit_text(&p, label, font_regular(12.0), rect.width() - 120.0);
    p.text(
        Pos2::new(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        lbl,
        font_regular(12.0),
        MUTED,
    );
    p.text(
        Pos2::new(rect.right(), rect.center().y),
        Align2::RIGHT_CENTER,
        value,
        font_mono(11.8),
        color,
    );
}

/// Small flat pill badge; returns its rect. `pos` is the top-left corner.
pub fn badge(p: &Painter, pos: Pos2, text: &str, fg: Color32, bg: Color32) -> Rect {
    let font = font_medium(10.0);
    let galley = p.layout_no_wrap(text.to_string(), font, fg);
    let size = Vec2::new(galley.size().x + 14.0, 20.0);
    let rect = Rect::from_min_size(pos, size);
    p.rect_filled(rect, CornerRadius::same(R_PILL), bg);
    p.galley(
        Pos2::new(rect.left() + 7.0, rect.top() + (20.0 - galley.size().y) / 2.0),
        galley,
        fg,
    );
    rect
}

/// Tinted pill label (return %, streaks, mood). Not interactive.
pub fn pill(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) -> Rect {
    let font = font_medium(11.0);
    let galley = text_galley(ui, text, font, fg);
    let w = galley.size().x + 18.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, CornerRadius::same(R_PILL), bg);
    p.galley(
        Pos2::new(rect.left() + 9.0, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    rect
}

/// Painted pill placed at an explicit position (for manual layouts). `height` is the height.
pub fn pill_at(p: &Painter, pos: Pos2, text: &str, fg: Color32, bg: Color32, font: FontId, pad_x: f32, height: f32) -> Rect {
    let galley = p.layout_no_wrap(text.to_string(), font, fg);
    let w = galley.size().x + pad_x * 2.0;
    let rect = Rect::from_min_size(pos, Vec2::new(w, height));
    p.rect_filled(rect, CornerRadius::same(R_PILL), bg);
    p.galley(
        Pos2::new(rect.left() + pad_x, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    rect
}

/// Status pill with a leading dot, painted in the current layout. Returns its rect.
pub fn status_pill(ui: &mut Ui, text: &str, color: Color32) -> Rect {
    let galley = text_galley(ui, text, font_medium(11.0), color);
    let w = galley.size().x + 30.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, CornerRadius::same(R_PILL), with_alpha(color, 26));
    p.circle_filled(Pos2::new(rect.left() + 11.0, rect.center().y), 3.2, color);
    p.galley(
        Pos2::new(rect.left() + 20.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    rect
}


// ---------- extra layout helpers (UI 10X) ----------

/// Two-letter initials for an avatar dot.
pub fn initials(name: &str) -> String {
    let mut it = name.split_whitespace().filter(|w| !w.is_empty());
    let first_word = it.next().unwrap_or("?");
    let mut chars = first_word.chars();
    let first = chars.next().unwrap_or('?');
    // Single-word names (e.g. "FusionMarket") use their first two letters;
    // multi-word names use the first letter of each of the first two words.
    let second = it
        .next()
        .and_then(|w| w.chars().next())
        .or_else(|| chars.next())
        .unwrap_or(first);
    format!(
        "{}{}",
        first.to_ascii_uppercase(),
        second.to_ascii_uppercase()
    )
}

/// Small uppercase field label above inputs.
pub fn field_label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(font_medium(11.0)).color(MUTED));
}

/// Quiet helper text under a control.
pub fn helper_text(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(font_regular(11.5)).color(FAINT));
}

/// Full-width primary button.
pub fn primary_button_full(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let w = ui.available_width();
    paint_button(ui, text, BtnKind::Primary, Some(w), 34.0, enabled)
}

/// Full-width soft button.
pub fn soft_button_full(ui: &mut Ui, text: &str, color: Color32, enabled: bool) -> Response {
    let w = ui.available_width();
    paint_button(ui, text, BtnKind::Soft(color), Some(w), 32.0, enabled)
}

/// Full-width danger button.
pub fn danger_button_full(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let w = ui.available_width();
    paint_button(ui, text, BtnKind::Danger, Some(w), 32.0, enabled)
}

/// Flat 30x30 icon-only button with tooltip.
pub fn icon_button(ui: &mut Ui, kind: Icon, tooltip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(30.0, 30.0), Sense::click());
    let hover = anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.12);
    let p = ui.painter_at(rect);
    let r = CornerRadius::same(R_CTRL);
    p.rect_filled(rect, r, blend(blend(SURFACE, SURFACE_2, hover), SURFACE_3, hover * 0.5));
    p.rect_stroke(rect, r, Stroke::new(1.0, blend(BORDER, BORDER_HI, hover)), StrokeKind::Inside);
    icon(&p, rect.center(), kind, blend(MUTED, TEXT, hover));
    if resp.has_focus() {
        focus_ring(&p, rect, r);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tooltip)
}

/// Clickable dropdown row (server suggestions, menu rows). Draws text left / optional check right.
pub fn select_row(ui: &mut Ui, text: &str, selected: bool, width: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::click());
    let p = ui.painter_at(rect);
    let hov = anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered(), 0.10);
    let r = CornerRadius::same(5);
    let fill = if selected { ACCENT_DIM } else { blend(SURFACE_2, SURFACE_3, hov) };
    p.rect_filled(rect, r, fill);
    let label = fit_text(&p, text, font_regular(12.5), rect.width() - 30.0);
    p.text(
        Pos2::new(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font_regular(12.5),
        if selected { TEXT } else { blend(MUTED, TEXT, hov) },
    );
    if selected {
        icon(&p, Pos2::new(rect.right() - 13.0, rect.center().y), Icon::Check, ACCENT);
    }
    if resp.has_focus() {
        focus_ring(&p, rect, r);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Centered empty state inside a card/region. Returns true if the CTA was clicked.
pub fn empty_state(ui: &mut Ui, kind: Icon, title: &str, body: &str, cta: Option<&str>) -> bool {
    let mut clicked = false;
    ui.vertical_centered(|ui| {
        ui.add_space(24.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(44.0, 44.0), Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, CornerRadius::same(12), SURFACE_2);
        p.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, BORDER), StrokeKind::Inside);
        icon(&p, rect.center(), kind, MUTED);
        ui.add_space(10.0);
        ui.label(RichText::new(title).font(font_medium(15.0)).color(TEXT));
        ui.add_space(2.0);
        ui.add(egui::Label::new(RichText::new(body).font(font_regular(12.0)).color(MUTED)).wrap());
        if let Some(label) = cta {
            ui.add_space(12.0);
            ui.allocate_ui_with_layout(Vec2::new(160.0, 34.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if primary_button_sized(ui, label, 160.0, 34.0, true).clicked() {
                    clicked = true;
                }
            });
        }
        ui.add_space(24.0);
    });
    clicked
}

/// Keyboard hint chip (e.g. "Ctrl 1").
pub fn kbd(ui: &mut Ui, text: &str) {
    let p = ui.painter();
    let g = p.layout_no_wrap(text.to_string(), font_mono(10.0), FAINT);
    let w = g.size().x + 12.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 18.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, CornerRadius::same(4), SURFACE_2);
    p.rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.0, BORDER), StrokeKind::Inside);
    p.galley(Pos2::new(rect.center().x - g.size().x / 2.0, rect.center().y - g.size().y / 2.0), g, FAINT);
}

// ---------- formatting ----------

/// 1234.5 -> "1,234.50"
pub fn thousands(x: f64) -> String {
    let neg = x < 0.0;
    let ax = x.abs();
    let s = format!("{:.2}", ax);
    let (int_part, frac) = s.split_once('.').unwrap_or((&s, "00"));
    let mut out = String::new();
    let chars: Vec<char> = int_part.chars().collect();
    for (i, ch) in chars.iter().enumerate() {
        out.push(*ch);
        let remaining = chars.len() - i - 1;
        if remaining > 0 && remaining % 3 == 0 {
            out.push(',');
        }
    }
    format!("{}{}.{}", if neg { "-" } else { "" }, out, frac)
}

/// With sign: "+$1,234.50" / "-$320.10". `currency` is a prefix symbol.
pub fn money_signed(x: f64, currency: &str) -> String {
    let sign = if x > 0.0001 {
        "+"
    } else if x < -0.0001 {
        "-"
    } else {
        ""
    };
    format!("{}{}{}", sign, currency, thousands(x.abs()))
}

/// Unsigned money: "$1,234.50" (negatives get a leading "-").
pub fn money(x: f64, currency: &str) -> String {
    format!(
        "{}{}{}",
        if x < -0.0001 { "-" } else { "" },
        currency,
        thousands(x.abs())
    )
}

/// "+$1.2k" / "-$320" (compact, for calendar cells).
pub fn money_short(x: f64, currency: &str) -> String {
    let sign = if x > 0.0 {
        "+"
    } else if x < 0.0 {
        "-"
    } else {
        ""
    };
    let ax = x.abs();
    if ax >= 1000.0 {
        format!("{}{}{:.1}k", sign, currency, ax / 1000.0)
    } else {
        format!("{}{}{:.0}", sign, currency, ax)
    }
}

/// Chart axis label: "$12.3k" / "$950".
pub fn money_axis(x: f64, currency: &str) -> String {
    let sign = if x < 0.0 { "-" } else { "" };
    let ax = x.abs();
    if ax >= 1_000_000.0 {
        format!("{}{}{:.2}M", sign, currency, ax / 1_000_000.0)
    } else if ax >= 1000.0 {
        format!("{}{}{:.1}k", sign, currency, ax / 1000.0)
    } else {
        format!("{}{}{:.0}", sign, currency, ax)
    }
}

/// 0.642 -> "64.2%"
pub fn pct(x: f64) -> String {
    format!("{:.1}%", x * 100.0)
}

pub fn r_mult(x: f64) -> String {
    format!("{:+.2}R", x)
}

pub fn price(x: f64, symbol: &str) -> String {
    let s = symbol.to_ascii_uppercase();
    let digits = if s.contains("JPY") {
        3
    } else if s.starts_with("XAU") || s.starts_with("XAG") {
        2
    } else if ["US30", "US500", "NAS100", "USTEC", "SPX500", "GER40", "UK100"]
        .iter()
        .any(|x| s.contains(x))
    {
        1
    } else if s.contains("BTC") || s.contains("ETH") {
        0
    } else {
        5
    };
    format!("{:.*}", digits, x)
}

/// Price with an explicit 2-decimal display (manual entries, summaries).
pub fn price2(x: f64) -> String {
    format!("{:.2}", x)
}

#[allow(dead_code)]
pub fn volume(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{:.0}", v)
    } else {
        format!("{:.2}", v)
    }
}

pub fn duration(secs: i64) -> String {
    if secs <= 0 {
        return "-".into();
    }
    if secs < 60 {
        format!("{}s", secs)
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 86_400 {
        format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60)
    } else {
        format!("{}d {}h", secs / 86_400, (secs % 86_400) / 3600)
    }
}

/// Local datetime from UTC ms: "29 Dec 14:05".
pub fn dt_short(ms: i64, tz_offset_mins: i32) -> String {
    let shifted = ms + tz_offset_mins as i64 * 60_000;
    DateTime::<Utc>::from_timestamp_millis(shifted)
        .map(|d| d.format("%d %b %H:%M").to_string())
        .unwrap_or_default()
}

/// "29 Dec 2026 14:05:22".
pub fn dt_long(ms: i64, tz_offset_mins: i32) -> String {
    let shifted = ms + tz_offset_mins as i64 * 60_000;
    DateTime::<Utc>::from_timestamp_millis(shifted)
        .map(|d| d.format("%d %b %Y %H:%M:%S").to_string())
        .unwrap_or_default()
}

/// "12s ago" · "4m ago" · "2h ago" · "3d ago". Caller adds "Saved"/"Synced" etc.
pub fn rel_time(ts_ms: i64, now_ms: i64) -> String {
    if ts_ms <= 0 {
        return "never".into();
    }
    let secs = ((now_ms - ts_ms).max(0)) / 1000;
    if secs < 5 {
        "just now".into()
    } else if secs < 60 {
        format!("{secs}s ago")
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("{}h ago", secs / 3600)
    } else {
        format!("{}d ago", secs / 86_400)
    }
}

/// Timezone offset label: "+05:00".
pub fn tz_label(mins: i32) -> String {
    let sign = if mins < 0 { '-' } else { '+' };
    let a = mins.abs();
    format!("{}{:02}:{:02}", sign, a / 60, a % 60)
}

pub fn pnl_color(pnl: f64) -> Color32 {
    if pnl > 0.0001 {
        GREEN
    } else if pnl < -0.0001 {
        RED
    } else {
        MUTED
    }
}

/// Good/bad colour for a side.
pub fn side_color(side: crate::model::Side) -> Color32 {
    match side {
        crate::model::Side::Long => GREEN,
        crate::model::Side::Short => RED,
    }
}
