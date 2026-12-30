# AGENTS.md — TraderLog

Global rules in `~/AGENTS.md` apply first. Project-specific rules below.

## Skills first (mandatory)

Before building, editing or reviewing anything here, read the matching skill in `.agents/skills/`
and name it in your report:

- every change → `traderlog-project-playbook`
- any Rust code → `rust-build-and-verify`
- any UI work → `egui-desktop-ui`
- finishing / reviewing / polishing any screen → `unslop-ui-quality` (mandatory: run it, screenshot it, critique it)
- storage / metrics / ingest → `local-first-sqlite-backend`
- new projects or big features → `software-architecture-playbook`

Index: `.agents/skills/README.md`.

## Project

Local-first trading journal: pure Rust, single binary, native egui window, embedded SQLite
(`rusqlite` bundled). Data stays on the user's PC. No server, no browser, no telemetry.

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cd ~/Development/traderlog
cargo check && cargo test && cargo build --release
./run.sh                                    # launch
TRADERLOG_DB=/tmp/opencode/smoke.db ./target/release/traderlog   # isolated run
```

- DB (default): `~/.local/share/traderlog/traderlog.db`; override with `TRADERLOG_DB`.
- Release artifact: `target/release/traderlog` — never commit `target/`, `*.db*`, `/exports`.
- Pure logic in `metrics.rs`/`ingest.rs`/`db.rs` with tests; UI in `app.rs`, `theme.rs`,
  `charts.rs`, `views/*.rs`. No SQL in UI, no egui types in logic modules.
- Charts are hand-painted with `egui::Painter` (no `egui_plot`/`egui_extras`).
- Metric definitions are documented in `metrics.rs` and README — change them only with tests and
  a note in the README.
- Never push to GitHub without Ulfat's explicit approval. Ask before sudo, installs, deletes.
- After bigger work: update README/playbook when architecture changes, journal in
  `~/AgentHome/journal/`.

## Done means

`cargo check` + `cargo test` pass, `cargo build --release` passes, app boots with a temp DB
without panic, every affected page was actually looked at (screenshot / live run) and passed the
`unslop-ui-quality` critique, and the report says PASS / FAIL / BLOCKED per command actually run.

## Non-negotiable: UI quality

Ulfat does not compromise on UI, effects, tiny details, and the "unslopped" feel. AI slop
(generic layouts, dead controls, emoji icons, cramped/overflowing text, fake polish) is a failure.
Read `.agents/skills/unslop-ui-quality/SKILL.md` and follow it before calling anything done.
