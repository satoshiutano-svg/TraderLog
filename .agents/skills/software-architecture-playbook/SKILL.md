---
name: software-architecture-playbook
description: How to design and ship a new piece of software end-to-end — pick the simplest stack that delivers the user outcome, map modules, build vertical slices, seed demo data, cover empty/error states, verify and document. Load at the start of any new project or major feature.
---

# Software architecture playbook (new projects and big features)

## 1. Start from the outcome, not the tech

Write one sentence: **who uses it, on what machine, to do what, instead of what**. Example:
"TraderLog: a trader on his own PC logs trades and sees P&L/edge stats — instead of paying for
TradeZella/TraderVue and sending his history to the cloud."

Then pick the **fewest moving parts** that deliver it:
- Desktop tool → one native GUI binary + embedded SQLite (no server, no browser, no Docker).
- Local data first → SQLite file in the user data dir; exports for sharing; sync is a later phase.
- New tech choice is allowed only when it clearly reduces total complexity. Reuse what is already
  installed and cached on this PC (toolchain hub, crates cache, SDKs) before downloading.

## 2. Module map before code

Write one line per module with a single responsibility and its dependency direction:
`model` (plain data types) ← `metrics` (pure rules) ← `db` (persistence) ← `ingest` (external
formats → model) ← `demo` (deterministic seed) ← UI (`theme`, `charts`, `views/*`, `app`).
Rules: no UI types in logic modules; no DB/clock/network inside pure functions; pass `now_ms` in;
UI never writes raw SQL.

## 3. Build in thin vertical slices

1. Data model + pure logic + tests (fast, no deps).
2. Persistence with schema + round-trip tests + idempotent upserts.
3. Deterministic demo data so the product is alive on first launch (no empty demo screen, no
   network required). Seed = fixed RNG (xorshift), 6+ months of realistic records, realistic mix
   of wins/losses/breakeven, a few meta fields filled, some journal entries.
4. UI shell (navigation + theme) then one page at a time: dashboard → list/detail + editing →
   secondary pages → settings. Every page has: empty state, loading/no-data text, error text on
   failed saves.
5. Polish: keyboard-friendly search, filters that reset, confirm step for destructive actions
   (two-click reset), status messages, CSV export, `--version` / `--help`, README.

## 4. Product quality bar (what "production grade" means here)

- **Fast**: startup < 1s, interactions instant; analytics precomputed per change; virtualized
  long lists; release profile `opt-level=3, lto="thin", codegen-units=1, strip=true`.
- **Honest numbers**: document metric formulas in code and README; handle divide-by-zero as
  `Option` ("—" in UI, never NaN/∞); round carefully only at display.
- **Safe state**: buffers for editable fields, save writes + reloads, no partial writes (DB
  transactions), destructive actions confirmed, data lives in a documented single file.
- **Private by default**: no telemetry, no accounts, no cloud calls; reads/writes only local DB
  and export folder.
- **Readable repo**: README with features, screenshots/ASCII, stack table, build/run/test commands,
  data path, schema, metric conventions, roadmap. LICENSE (MIT). `build.sh` / `run.sh`.
  A project playbook skill in `.agents/skills/` and a project `AGENTS.md`.

## 5. Verify gates before saying "done"

```bash
cargo check && cargo test && cargo build --release
./target/release/<app> --version
# launch briefly with a temp DB to confirm the window boots without panic
TRADERLOG_DB=/tmp/opencode/smoke.db DISPLAY=:0 timeout 6 ./target/release/<app>; echo $?
```

Report PASS / FAIL / BLOCKED for each command actually ran. Anything not run = not verified.
Clean scratch files in `/tmp/opencode`; never commit binaries, DBs or secrets (`.gitignore`:
`/target`, `*.db*`, `/exports`, `/env.sh`).

## 6. Roadmap honesty

Keep a short roadmap in README for what is NOT built yet (e.g. broker sync, what-if replay), so
nobody mistakes a plan for a feature. Build the integration points for the next phase now (e.g.
raw `deals` table + `ingest::build_trades` before any MT5 EA exists).

## 7. Working style on this PC

Simple English, decide small technical details yourself, ask only high-impact product choices,
work end-to-end, check `git status` before edits, never push without permission, never sudo or
delete user files without asking. Journal what you shipped.
