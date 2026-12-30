//! "Midnight Terminal" design system: colours, type, painted widgets, formatting.
//!
//! Tokens first, widgets second, string/number formatting last. Views should only
//! ever paint through these helpers so spacing, radii and colours stay consistent.

use chrono::{DateTime, Utc};
use eframe::egui;
use egui::epaint::Shadow;
use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, Mesh, Painter, Pos2, Rect,
    Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};
use std::sync::Arc;

// ---------- palette: deep ink + electric azure + mint / coral ----------
pub const BG: Color32 = Color32::from_rgb(7, 11, 18);
pub const SIDEBAR: Color32 = Color32::from_rgb(9, 14, 23);
pub const SURFACE: Color32 = Color32::from_rgb(15, 22, 35);
pub const SURFACE_2: Color32 = Color32::from_rgb(20, 29, 45);
pub const SURFACE_3: Color32 = Color32::from_rgb(27, 38, 58);
pub const FIELD: Color32 = Color32::from_rgb(10, 15, 25);
pub const BORDER: Color32 = Color32::from_rgb(27, 38, 56);
pub const BORDER_HI: Color32 = Color32::from_rgb(44, 60, 88);
pub const TEXT: Color32 = Color32::from_rgb(238, 243, 250);
pub const MUTED: Color32 = Color32::from_rgb(141, 156, 180);
pub const FAINT: Color32 = Color32::from_rgb(92, 108, 134);
pub const GREEN: Color32 = Color32::from_rgb(52, 211, 153);
pub const RED: Color32 = Color32::from_rgb(255, 96, 112);
pub const ACCENT: Color32 = Color32::from_rgb(76, 155, 255);
pub const ACCENT_2: Color32 = Color32::from_rgb(56, 189, 248);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(22, 44, 78);
pub const YELLOW: Color32 = Color32::from_rgb(245, 183, 74);
pub const PURPLE: Color32 = Color32::from_rgb(167, 139, 250);

pub const R_CARD: u8 = 16;
pub const R_CTRL: u8 = 10;
pub const PAD: f32 = 18.0;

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
/// Numbers in tables, axes and KPIs — Ubuntu Mono.
pub fn font_mono(size: f32) -> FontId {
    FontId::monospace(size)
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
        style.spacing.scroll = egui::style::ScrollStyle::thin();

        let mut v = egui::Visuals::dark();
        v.panel_fill = BG;
        v.window_fill = SURFACE_2;
        v.window_stroke = Stroke::new(1.0, BORDER_HI);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(10);
        v.window_shadow = Shadow {
            offset: [0, 10],
            blur: 28,
            spread: 0,
            color: Color32::from_rgba_premultiplied(0, 0, 0, 90),
        };
        v.popup_shadow = Shadow {
            offset: [0, 8],
            blur: 22,
            spread: 0,
            color: Color32::from_rgba_premultiplied(0, 0, 0, 90),
        };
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

// ---------- atmosphere ----------

/// Smooth radial glow that fades to transparent at the rim (triangle fan gradient).
/// `_layers` is kept for call-site compatibility and no longer affects smoothness.
pub fn soft_glow(p: &Painter, center: Pos2, radius: f32, color: Color32, _layers: usize, max_alpha: u8) {
    let n = 64usize;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, with_alpha(color, max_alpha));
    let edge = with_alpha(color, 0);
    for i in 0..n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(
            center + Vec2::new(a.cos() * radius, a.sin() * radius),
            edge,
        );
    }
    for i in 0..n {
        mesh.add_triangle(0, 1 + i as u32, 1 + ((i + 1) % n) as u32);
    }
    p.add(Shape::mesh(mesh));
}

/// Faint aurora glow behind every page (painted first, widgets go on top).
pub fn page_backdrop(ui: &Ui) {
    let rect = ui.max_rect();
    let p = ui.painter_at(rect);
    soft_glow(
        &p,
        Pos2::new(rect.right() - 70.0, rect.top() - 40.0),
        480.0,
        ACCENT,
        16,
        7,
    );
    soft_glow(
        &p,
        Pos2::new(rect.left() + 40.0, rect.bottom() + 40.0),
        420.0,
        ACCENT_2,
        14,
        4,
    );
}

/// Blue-tinted radial haze for hero surfaces (call inside a card after its fill).
pub fn card_glow(p: &Painter, rect: Rect) {
    let clip = p.with_clip_rect(rect.intersect(p.clip_rect()));
    soft_glow(
        &clip,
        Pos2::new(rect.right() - 30.0, rect.top() + 10.0),
        360.0,
        ACCENT,
        16,
        6,
    );
    soft_glow(
        &clip,
        Pos2::new(rect.left() + 30.0, rect.bottom() - 10.0),
        300.0,
        ACCENT_2,
        12,
        4,
    );
}

// ---------- surfaces ----------

pub fn card_frame() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(R_CARD))
        .inner_margin(Margin::same(PAD as i8))
        .shadow(Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: Color32::from_rgba_premultiplied(0, 0, 0, 56),
        })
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

/// Tiny uppercase section label.
pub fn eyebrow(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text.to_uppercase()).font(font_medium(10.0)).color(FAINT));
}

/// Card / section title.
pub fn section_title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(font_medium(14.5)).color(TEXT));
}

/// Standard page header: eyebrow + title on the left, custom controls on the right.
pub fn page_header(ui: &mut Ui, eyebrow_text: &str, title: &str, right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(
                RichText::new(eyebrow_text.to_uppercase())
                    .font(font_medium(10.0))
                    .color(ACCENT),
            );
            ui.label(RichText::new(title).font(font_medium(25.0)).color(TEXT));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            right(ui);
        });
    });
}

pub fn hline(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(0), with_alpha(BORDER, 180));
}

// ---------- buttons & inputs ----------

/// Lay text out with a placeholder colour so callers can recolour on paint via the
/// `fallback_color` argument of `Painter::galley`.
fn text_galley(ui: &Ui, text: &str, font: FontId, _color: Color32) -> std::sync::Arc<egui::Galley> {
    ui.painter().layout_no_wrap(text.to_string(), font, Color32::PLACEHOLDER)
}

fn paint_button(
    ui: &mut Ui,
    text: &str,
    kind: BtnKind,
    width: Option<f32>,
    height: f32,
) -> Response {
    let font = font_medium(if height >= 34.0 { 13.0 } else { 12.5 });
    let galley = text_galley(ui, text, font, TEXT);
    let w = width.unwrap_or((galley.size().x + 30.0).max(72.0));
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height), Sense::click());
    let hover = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
    let down = resp.is_pointer_button_down_on();
    let p = ui.painter_at(rect);
    let radius = CornerRadius::same(R_CTRL);
    match kind {
        BtnKind::Primary => {
            let base = blend(ACCENT, Color32::WHITE, 0.12 * hover);
            let fill = if down { blend(base, Color32::WHITE, 0.10) } else { base };
            p.rect_filled(rect.translate(Vec2::new(0.0, 0.0)), radius, fill);
            if hover > 0.01 {
                let glow = with_alpha(ACCENT, (34.0 * hover) as u8);
                p.rect_filled(rect.expand(2.0), CornerRadius::same(R_CTRL + 2), glow);
                p.rect_filled(rect, radius, fill);
            }
            p.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0, blend(ACCENT, Color32::WHITE, 0.38)),
                StrokeKind::Inside,
            );
            p.galley(
                Pos2::new(
                    rect.center().x - galley.size().x / 2.0,
                    rect.center().y - galley.size().y / 2.0,
                ),
                galley,
                BG,
            );
        }
        BtnKind::Soft(color) => {
            let fill = blend(SURFACE_2, color, 0.07 + 0.10 * hover);
            p.rect_filled(rect, radius, fill);
            p.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0, blend(BORDER, color, 0.28 + 0.45 * hover)),
                StrokeKind::Inside,
            );
            let col = blend(color, Color32::WHITE, 0.15 * hover);
            let g = text_galley(ui, text, font_medium(if height >= 34.0 { 13.0 } else { 12.0 }), col);
            p.galley(
                Pos2::new(
                    rect.center().x - g.size().x / 2.0,
                    rect.center().y - g.size().y / 2.0,
                ),
                g,
                col,
            );
        }
        BtnKind::Danger => {
            let base = blend(RED, Color32::BLACK, 0.08 * hover);
            let fill = if down { blend(base, Color32::BLACK, 0.15) } else { base };
            p.rect_filled(rect, radius, fill);
            p.galley(
                Pos2::new(
                    rect.center().x - galley.size().x / 2.0,
                    rect.center().y - galley.size().y / 2.0,
                ),
                galley,
                Color32::from_rgb(20, 8, 10),
            );
        }
        BtnKind::Ghost => {
            if hover > 0.01 {
                p.rect_filled(rect, radius, blend(SURFACE, SURFACE_3, hover));
            }
            let col = blend(MUTED, TEXT, hover);
            let g = text_galley(ui, text, font_medium(12.5), col);
            p.galley(
                Pos2::new(
                    rect.center().x - g.size().x / 2.0,
                    rect.center().y - g.size().y / 2.0,
                ),
                g,
                col,
            );
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

enum BtnKind {
    Primary,
    Soft(Color32),
    Danger,
    Ghost,
}

/// Solid accent button.
pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    paint_button(ui, text, BtnKind::Primary, None, 34.0)
}

/// Subtle tinted outlined button.
pub fn soft_button(ui: &mut Ui, text: &str, color: Color32) -> Response {
    paint_button(ui, text, BtnKind::Soft(color), None, 30.0)
}

/// Compact tinted button for inline actions.
pub fn small_button(ui: &mut Ui, text: &str, color: Color32) -> Response {
    paint_button(ui, text, BtnKind::Soft(color), None, 28.0)
}

/// Solid red destructive button.
pub fn danger_button(ui: &mut Ui, text: &str) -> Response {
    paint_button(ui, text, BtnKind::Danger, None, 32.0)
}

/// Text-only quiet button.
#[allow(dead_code)]
pub fn ghost_button(ui: &mut Ui, text: &str) -> Response {
    paint_button(ui, text, BtnKind::Ghost, None, 28.0)
}

/// Pill-shaped toggle chip.
pub fn chip(ui: &mut Ui, text: &str, selected: bool, accent: Color32) -> Response {
    let font = font_medium(11.5);
    let galley = text_galley(ui, text, font, TEXT);
    let w = (galley.size().x + 20.0).max(34.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 27.0), Sense::click());
    let p = ui.painter_at(rect);
    let radius = CornerRadius::same(14);
    let (fill, stroke, fg) = if selected {
        (
            blend(SURFACE, accent, 0.20),
            blend(BORDER, accent, 0.72),
            TEXT,
        )
    } else if resp.hovered() {
        (SURFACE_2, BORDER_HI, TEXT)
    } else {
        (with_alpha(SURFACE, 200), BORDER, MUTED)
    };
    p.rect_filled(rect, radius, fill);
    p.rect_stroke(rect, radius, Stroke::new(1.0, stroke), StrokeKind::Inside);
    if selected {
        p.circle_filled(Pos2::new(rect.left() + 9.0, rect.center().y), 2.0, accent);
        p.galley(
            Pos2::new(rect.left() + 15.0, rect.center().y - galley.size().y / 2.0),
            galley,
            fg,
        );
    } else {
        p.galley(
            Pos2::new(
                rect.center().x - galley.size().x / 2.0,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            fg,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Segmented pill control. Returns the index clicked this frame.
pub fn segmented(ui: &mut Ui, items: &[(&str, bool)]) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    let font = font_medium(11.5);
    let galleys: Vec<_> = items
        .iter()
        .map(|(t, _)| text_galley(ui, t, font.clone(), TEXT))
        .collect();
    let pad_x = 11.0;
    let gap = 2.0;
    let h = 30.0;
    let total_w: f32 = galleys.iter().map(|g| g.size().x + pad_x * 2.0).sum::<f32>()
        + gap * (items.len().saturating_sub(1)) as f32
        + 6.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, h + 6.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, CornerRadius::same(11), FIELD);
    p.rect_stroke(rect, CornerRadius::same(11), Stroke::new(1.0, BORDER), StrokeKind::Inside);

    let mut x = rect.left() + 3.0;
    let mut clicked = None;
    for (i, (text, selected)) in items.iter().enumerate() {
        let w = galleys[i].size().x + pad_x * 2.0;
        let r = Rect::from_min_size(Pos2::new(x, rect.top() + 3.0), Vec2::new(w, h));
        let resp = ui.interact(r, ui.scope_id().with(("seg", i, text)), Sense::click());
        let hover = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
        if *selected {
            let fill = blend(SURFACE_2, ACCENT, 0.22);
            p.rect_filled(r, CornerRadius::same(8), fill);
            p.rect_stroke(
                r,
                CornerRadius::same(8),
                Stroke::new(1.0, blend(BORDER, ACCENT, 0.55)),
                StrokeKind::Inside,
            );
        } else if hover > 0.01 {
            p.rect_filled(r, CornerRadius::same(8), blend(FIELD, SURFACE_3, hover * 0.9));
        }
        let col = if *selected {
            TEXT
        } else {
            blend(MUTED, TEXT, hover)
        };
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

fn field_frame(focused: bool) -> Frame {
    Frame::new()
        .fill(FIELD)
        .stroke(Stroke::new(1.0, if focused { blend(BORDER, ACCENT, 0.8) } else { BORDER }))
        .corner_radius(CornerRadius::same(R_CTRL))
        .inner_margin(Margin::symmetric(10, 8))
}

/// Styled single-line input with consistent focus ring.
pub fn text_field(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> Response {
    let resp = ui.add(
        egui::TextEdit::singleline(value)
            .frame(field_frame(false))
            .hint_text(RichText::new(hint).font(font_regular(12.5)).color(FAINT))
            .font(font_regular(13.0))
            .text_color(TEXT)
            .desired_width(width),
    );
    paint_focus_ring(ui, &resp);
    resp
}

/// Styled multi-line input.
pub fn text_area(ui: &mut Ui, value: &mut String, hint: &str, rows: usize) -> Response {
    let resp = ui.add(
        egui::TextEdit::multiline(value)
            .frame(field_frame(false))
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
    let r = CornerRadius::same(R_CTRL);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            resp.rect.expand(1.0),
            r,
            Stroke::new(1.4, with_alpha(ACCENT, 200)),
            StrokeKind::Outside,
        );
    } else if resp.hovered() {
        ui.painter().rect_stroke(
            resp.rect,
            r,
            Stroke::new(1.0, BORDER_HI),
            StrokeKind::Inside,
        );
    }
}

/// Custom animated checkbox row.
pub fn checkbox(ui: &mut Ui, checked: &mut bool, label: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
    if resp.clicked() {
        *checked = !*checked;
    }
    let box_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 11.0, rect.center().y),
        Vec2::new(18.0, 18.0),
    );
    let p = ui.painter_at(rect);
    let hover = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.12);
    let t = ui.ctx().animate_bool_with_time(resp.id.with("on"), *checked, 0.14);
    if hover > 0.01 {
        p.rect_filled(rect, CornerRadius::same(8), blend(SURFACE, SURFACE_2, hover));
    }
    let fill = blend(FIELD, ACCENT, t);
    let stroke = blend(blend(BORDER_HI, ACCENT, t), Color32::WHITE, 0.10 * hover);
    p.rect_filled(box_rect, CornerRadius::same(6), fill);
    p.rect_stroke(box_rect, CornerRadius::same(6), Stroke::new(1.2, stroke), StrokeKind::Inside);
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
        Pos2::new(rect.left() + 30.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font_regular(13.0),
        if *checked { TEXT } else { blend(MUTED, TEXT, 0.35) },
    );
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
    let mut clicked_on: Option<i32> = None;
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
        clicked_on = Some(*rating);
    }
    let _ = clicked_on;
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    changed
}

/// Small painted chevron button (calendar prev / next).
pub fn chevron_button(ui: &mut Ui, left: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), Sense::click());
    let p = ui.painter_at(rect);
    let hover = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    p.rect_filled(rect, CornerRadius::same(8), blend(SURFACE_2, SURFACE_3, hover));
    p.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, blend(BORDER, BORDER_HI, hover)),
        StrokeKind::Inside,
    );
    let c = rect.center();
    let col = blend(MUTED, TEXT, hover);
    let s = Stroke::new(1.6, col);
    let sgn = if left { 1.0 } else { -1.0 };
    let a = Pos2::new(c.x + 2.4 * sgn, c.y - 4.2);
    let b = Pos2::new(c.x - 2.0 * sgn, c.y);
    let d = Pos2::new(c.x + 2.4 * sgn, c.y + 4.2);
    p.line_segment([a, b], s);
    p.line_segment([b, d], s);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Round icon-only close button with painted X.
pub fn close_button(ui: &mut Ui) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), Sense::click());
    let p = ui.painter_at(rect);
    let hover = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    p.rect_filled(rect, CornerRadius::same(8), blend(SURFACE_2, SURFACE_3, hover));
    p.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, blend(BORDER, BORDER_HI, hover)),
        StrokeKind::Inside,
    );
    let c = rect.center();
    let s = Stroke::new(1.6, blend(MUTED, TEXT, hover));
    p.line_segment([Pos2::new(c.x - 4.0, c.y - 4.0), Pos2::new(c.x + 4.0, c.y + 4.0)], s);
    p.line_segment([Pos2::new(c.x + 4.0, c.y - 4.0), Pos2::new(c.x - 4.0, c.y + 4.0)], s);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Compact stat row: label left, monospace value right.
pub fn stat_line(ui: &mut Ui, label: &str, value: &str, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 27.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.text(
        Pos2::new(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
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

/// Small rounded badge; returns its rect. `pos` is the top-left corner.
pub fn badge(p: &Painter, pos: Pos2, text: &str, fg: Color32, bg: Color32) -> Rect {
    let font = font_medium(9.8);
    let galley = p.layout_no_wrap(text.to_string(), font, fg);
    let size = Vec2::new(galley.size().x + 14.0, 19.0);
    let rect = Rect::from_min_size(pos, size);
    p.rect_filled(rect, CornerRadius::same(6), bg);
    p.galley(
        Pos2::new(rect.left() + 7.0, rect.top() + (19.0 - galley.size().y) / 2.0),
        galley,
        fg,
    );
    rect
}

/// Tinted rounded pill (return %, streaks, day summary). Not interactive.
pub fn pill(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) -> Rect {
    let font = font_medium(11.0);
    let galley = text_galley(ui, text, font, fg);
    let w = galley.size().x + 18.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 23.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, CornerRadius::same(12), bg);
    p.galley(
        Pos2::new(rect.left() + 9.0, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    rect
}

/// Painted pill placed at an explicit position (for manual layouts). `size` is the height.
pub fn pill_at(p: &Painter, pos: Pos2, text: &str, fg: Color32, bg: Color32, font: FontId, pad_x: f32, height: f32) -> Rect {
    let galley = p.layout_no_wrap(text.to_string(), font, fg);
    let w = galley.size().x + pad_x * 2.0;
    let rect = Rect::from_min_size(pos, Vec2::new(w, height));
    p.rect_filled(rect, CornerRadius::same((height / 2.0).round().clamp(1.0, 255.0) as u8), bg);
    p.galley(
        Pos2::new(rect.left() + pad_x, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    rect
}

/// Soft horizontal pill accent bar used for decorative underlines.
#[allow(dead_code)]
pub fn gradient_rule(p: &Painter, rect: Rect, color: Color32) {
    let mut mesh = Mesh::default();
    let left = with_alpha(color, 0);
    let right = color;
    let idx = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), left);
    mesh.colored_vertex(rect.right_top(), right);
    mesh.colored_vertex(rect.right_bottom(), right);
    mesh.colored_vertex(rect.left_bottom(), left);
    mesh.add_triangle(idx, idx + 1, idx + 2);
    mesh.add_triangle(idx, idx + 2, idx + 3);
    p.add(Shape::mesh(mesh));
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
    let sign = if x > 0.0 {
        "+"
    } else if x < 0.0 {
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
        if x < 0.0 { "-" } else { "" },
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

pub fn pnl_color(pnl: f64) -> Color32 {
    if pnl > 0.0 {
        GREEN
    } else if pnl < 0.0 {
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
