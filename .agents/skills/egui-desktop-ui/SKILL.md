---
name: egui-desktop-ui
description: Build fast native desktop GUIs with eframe/egui 0.38 in pure Rust — app shell, dark theme, custom-painted cards/charts/tables, scrolling, editing buffers, keyboard-safe patterns and the API traps of newer egui. Load before touching any egui/eframe UI code.
---

# egui / eframe desktop UI (0.38)

One binary, native window, no browser, no JS. `eframe = "0.38"` + `egui = "0.38"` (glow backend,
default features). Charts, tables and badges are hand-painted with `egui::Painter` — no
`egui_plot` / `egui_extras` unless truly needed.

## App shell

```rust
fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("App").with_app_id("app")
            .with_inner_size([1440.0, 900.0]).with_min_inner_size([1080.0, 680.0]),
        ..Default::default()
    };
    eframe::run_native("App", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
```

- `App::new(cc)`: call `theme::setup(&cc.egui_ctx)`, open DB, seed demo if empty, then
  `app.reload()`.
- **egui 0.38 App trait**: implement `fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame)` (NOT `update(ctx, frame)` — it no longer exists; optional `fn logic(&mut self, ctx, frame)` runs before each `ui`). The root `ui` has no margin/background.
- **Panels in 0.38**: `egui::Panel::left("sidebar").exact_size(196.0).resizable(false).frame(Frame::new().fill(SIDEBAR).inner_margin(Margin::same(14))).show(ui, |ui| ...)` then `egui::CentralPanel::default().frame(...).show(ui, |ui| ...)` — `SidePanel`/`TopBottomPanel` are gone, panels take `&mut Ui`, not `&Context`.
- **Styles in 0.38**: `ctx.style()` / `ctx.set_style()` are gone. Use `ctx.set_theme(egui::ThemePreference::Dark)` + `ctx.all_styles_mut(|style| { ... style.visuals = v; })` (or `style_mut_of(Theme::Dark, ...)` / `set_visuals_of`).
- **Screenshots in 0.38**: `ctx.request_screenshot(move |img: Arc<egui::ColorImage>| ...)` (the old `Event::Screenshot` is gone). `ColorImage::size()` + `as_raw()` (RGBA) let you dump a PPM without any image crate.
- Layout state machine: one `page: Page` enum + per-page buffer fields on `App`. Views are plain
  functions `pub fn show(app: &mut App, ui: &mut egui::Ui)`.

## Visual system (dark, GitHub-style)

Define palette + helpers once in `theme.rs`: `BG #0d1117`, `SIDEBAR #0f141b`, `CARD #161b22`,
`CARD_HOVER #1e252e`, `BORDER #262e3a`, `TEXT #e6edf3`, `MUTED #8b949e`, `FAINT #5a636e`,
`GREEN #3fb950`, `RED #f85149`, `ACCENT #58a6ff`, `YELLOW #d29922`, `PURPLE #a371f7`, plus
`GREEN_DIM/RED_DIM/ACCENT_DIM` for blends. Set `Visuals::dark()` overrides in `theme::setup`:
`panel_fill`, `window_fill`, `extreme_bg_color`, `widgets.*.bg_fill/bg_stroke/corner_radius`,
`selection`, `override_text_color`.

Helpers worth having: `with_alpha`, `blend(bg, fg, alpha)`, `chip(ui, text, selected, accent)`
(pill toggle button), `card_frame()` (Frame fill+stroke+CornerRadius+inner Margin), `kpi_card`
(painted), `badge(painter, pos, text, fg, bg)`, `hline(ui)`, `section_title`, `truncate`,
number formatters (`thousands`, `money_signed`, `money`, `money_short`, `money_axis`, `pct`,
`r_mult`, `price`, `duration`, `dt_short`, `dt_long`, `pnl_color`).

## Hand-painted widgets and charts (the reliable way)

```rust
let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::hover()); // or Sense::click()
let p = ui.painter_at(rect);
p.rect_filled(rect, CornerRadius::same(10), CARD);
p.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, BORDER), StrokeKind::Inside);
p.text(pos, Align2::LEFT_CENTER, "text", FontId::proportional(12.0), TEXT);
p.line_segment([a, b], Stroke::new(1.0, BORDER));
p.circle_filled(c, r, color);
p.add(Shape::line(points, Stroke::new(2.0, color)));
p.add(Shape::convex_polygon(points, fill, Stroke::NONE)); // area fill = trapezoids per segment
```

- Charts: map data to `plot` rect (`pad_l 62, pad_r 10, pad_t 12, pad_b 20`); draw horizontal grid
  + y labels; dashed baseline (loop 5px segments); trapezoid area fill; 2px line; last-point dot;
  hover: nearest index from `resp.hover_pos()`, crosshair + dot + tooltip box clamped inside rect.
- Calendar heatmap: 7 columns Mon..Sun, 6 rows, cell color = `blend(CARD, GREEN/RED, 0.14 + 0.52 * |pnl|/max_abs)`.
- Breakdown bars: diverging around center, label left, money right, max abs scales half-width.
- Histogram: slot per bucket, bar height relative to max count, hover shows net P&L.
- Tables: fixed column x-offsets with a `paint_header` and `paint_row` pair. Virtualize long
  lists with `egui::ScrollArea::vertical().id_salt("x").auto_shrink([false, false]).show_rows(ui, row_h, n, |ui, range| { ... })`.
- Return `Response` from row painters so `if resp.clicked() { select(id) }` works.

## Editing pattern (never edit DB-backed structs live)

Load DB row into buffer fields when selected (`select_trade(id)` → `load_trade_buffers`), bind
`TextEdit::singleline(&mut app.edit_setup)` / `multiline` to buffers, write back on explicit
"Save" (`db.save_meta(...)` → `reload()` → reload buffers), show `meta_status` text.
Same pattern for journal entries and settings (`apply_settings`).

## API notes / traps (0.38)

- `CornerRadius::same(u8)` replaces old `Rounding`; `Margin::same(i8)` replaces old `Margin` f32;
  `rect_stroke` requires 4th arg `StrokeKind::Inside`; `Frame::new()` (not `Frame::none()`).
- `ScrollArea::id_salt(...)` (renamed from `id_source`). `ui.allocate_ui_with_layout(size, layout, |ui| ...)`.
- `Button::new(RichText).fill(c).stroke(Stroke).corner_radius(u8).min_size(vec2)`.
- `DragValue::new(&mut f64).speed(..).range(a..=b).prefix(..).suffix(..).max_decimals(n)`.
- `Painter::galley(pos, galley, fallback_color)`, `layout_no_wrap(text, font, color)`.
- Avoid rarely-used egui APIs (custom scroll styles, `RichText::background_color` layouts, plot
  widgets, drag-and-drop) unless you verify them against the crate source in
  `~/.cargo/registry/src/` first.
- When the window opens, run `cargo check` and then launch the binary for a few seconds with
  `DISPLAY=:0` to make sure it does not panic at startup.

## Performance rules

- Compute heavy aggregates (`Summary`, breakdowns, equity) once per data/filter change, not per frame.
- For 5k+ trades, never render every row — use `show_rows`; keep trades in memory as `Vec<Trade>`,
  filtering builds index `Vec<usize>`.
- Keep closures light; clone small strings (currency symbol) before closures to satisfy the borrow checker.
