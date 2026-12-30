---
name: unslop-ui-quality
description: The "not done at compiles" UI mindset — run the real app, screenshot every page, critique like a fussy designer, and fix slop until it looks like a paid native desktop product. Load before calling any UI/feature finished, or when reviewing/polishing screens in TraderLog or any desktop app.
---

# Unslop UI quality — "it compiles" is not done

Ulfat does not compromise on UI. Most AI-built software looks AI-made because the agent stopped at
"it builds and renders". This skill is the mandatory second half of the job: **look at it, hate the
weak parts, fix them**.

## The rule

A feature is done when:
1. Logic is tested (`cargo test` PASS), and
2. The real running app has been seen with real data on every state, and
3. A harsh visual pass has been done and the obvious slop is gone.

Never claim a screen is "polished" or "production grade" without looking at it. If a screenshot
cannot be taken, say so — do not fake it.

## How to see the app

- Launch with an isolated DB: `TRADERLOG_DB=/tmp/opencode/ui.db DISPLAY=:0 ./target/release/traderlog &`
  (Wayland session: also works under XWayland with DISPLAY=:0; XDG_SESSION_TYPE may be wayland).
- Screenshot: `gnome-screenshot -w -f /tmp/opencode/shot.png` or
  `import -window <id> /tmp/opencode/shot.png` (ImageMagick) or `grim` on Wayland; find the window
  with `xdotool search --name TraderLog` / `wmctrl -l`. Then open the PNG and actually look at it.
- Drive interactions if possible: `xdotool` clicks/keys under X11, or add a temporary hidden
  `TRADERLOG_PAGE=trades|journal|reports|settings` env switch in `App::new` for screenshot runs
  (keep it small and documented; remove before final if it feels like debug clutter — or keep as a
  useful power feature).
- Check every page + states: Dashboard (month with data, empty period `Today` at weekend),
  Trades (table, filters active, detail panel open, narrow width, long note/tags), Journal
  (day with data, day without data, long note), Reports (all cards, long keys), Settings
  (default, confirm reset visible, status messages), plus window at min size 1080×680.

## What to critique (the designer's eyes)

**Layout & spacing**
- Consistent 8px rhythm: card padding 14–16, gaps 8–10, page padding 16. No accidental 3px vs 5px
  differences between neighbouring cards.
- Columns align top, cards in a row share height feel, nothing clipped or overlapping at 1080px.
- No dead whitespace block, no squeezed text, no horizontal scroll for tables unless intended.
- Sidebar: active item clearly marked, icons aligned, bottom block not colliding at 680px height.

**Type & numbers**
- One hierarchy: page title 21, card title 14, body 12–13, micro-labels 10.5–11.5.
- All money/price/R/percent numbers in monospace, right-aligned, `+`/`-` sign always shown for P&L.
- Colors: green for profit, red for loss, muted grey for neutral — never colour-only meaning
  (signs and W/L text also present). Contrast on muted text still readable on `#0d1117`.
- Truncate long strings with `…`, never let text overflow a card or column.

**State & feedback**
- Every clickable row/button reacts on hover; selected row is obvious (accent dim fill + border).
- Buttons that do nothing = slop. Every control has a real action and visible result.
- Save actions show "Saved" / error text; destructive actions need two-step confirm.
- Empty states are real sentences ("No closed trades in this period"), not blank boxes or zeros
  pretending to be data. Charts handle 0/1 points without NaN or ugly spikes.
- Tooltips/hover values work on charts and calendar; no flicker; tooltip stays inside the card.

**Charts & custom painting**
- Axis labels don't collide; grid lines subtle; fill gradient/trapezoids clean; line crisp.
- Calendar cells: today marked, days with no trades faint, P&L readable, profit factor/win rate
  not overcrowded.
- Bars centered on zero baseline, values right-aligned, labels shortened cleanly.
- Iconography: simple geometric strokes, same weight everywhere (hand-drawn via Painter, no emoji).

**Anti-slop list (auto-fail)**
- Emoji as icons, emoji in titles, hype wording ("Supercharge", "Unleash", "AI-powered").
- Generic purple gradients, glassmorphism, drop shadows everywhere, rounded-everything.
- Placeholder/dummy buttons, dead links, lorem text, "coming soon" panels inside the main flow.
- Inconsistent corner radii (8 vs 10 vs 13 mixed randomly), random accent colours per page.
- Numbers jumping width while changing, `1e12`-style formatting, `-0.00`, `NaN%`, "inf".
- Unlabeled mystery icons, unlabeled inputs, missing units ($, lots, R, %, min).
- Stretched layouts on ultrawide with no max width on forms (Settings col max 760 is right).

## Polish moves that raise quality cheaply (in egui)

- Hover fill on table rows and sidebar items; pointer cursor on clickable rows
  (`resp.on_hover_cursor(egui::CursorIcon::PointingHand)`).
- Subtle divider lines `with_alpha(BORDER, 80)` instead of heavy borders; card `1px` border + 10 radius.
- Tiny section eyebrows: uppercase 10.5 faint text; consistent letter-spaced look via spacing.
- Badge pills for side (LONG green / SHORT red), status and tags.
- Tooltips (`resp.on_hover_ui(...)` / custom painted boxes) on stats explaining the formula briefly.
- Keyboard: `Esc` closes trade detail; `/` or `Ctrl+F` focuses search; `Ctrl+S` saves when editing.
- Smooth focus: highlight the selected calendar day / trade row.
- Icon buttons: keep them sparse, painted with 1.6px strokes, aligned to the same optical center.

## Rhythm

After the first visual pass, fix the biggest 3–5 offenders, rebuild, screenshot again. Repeat until
nothing embarrassing remains. Report honestly what was fixed and what is still weak.
