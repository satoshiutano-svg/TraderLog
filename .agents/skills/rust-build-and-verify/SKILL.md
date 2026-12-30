---
name: rust-build-and-verify
description: Rust project workflow for this PC — cargo check/test/build, offline-friendly crate fetching, release profile, Windows cross-build, error handling and module conventions. Load before writing or changing Rust code in any project.
---

# Rust build and verify

Rust is installed at `~/.cargo/bin` (rustc/cargo 1.101, edition 2021). Always put it on PATH
inside shell calls: `export PATH="$HOME/.cargo/bin:$PATH"`.

## The loop (always in this order)

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cargo fetch                 # only when Cargo.lock is missing or deps changed
cargo check                 # fast API/type feedback (run after every edit batch)
cargo test                  # pure logic must have passing tests
cargo build --release       # final binary; target/release/<name>
cargo clippy --all-targets -- -D warnings   # run when network/crates allow; fix real lints
cargo fmt                   # keep formatting clean
```

- First `cargo fetch` on this PC can be slow/flaky (shared network). If DNS or TLS errors appear,
  retry in a loop (`for i in 1..5; do cargo fetch && break; sleep 4; done`); crates are cached in
  `~/.cargo/registry`, so retries resume. Never delete that cache.
- Newest crates.io versions are newer than model training data. Write the obvious, bold API first,
  then let `cargo check` teach you the exact signature — do not guess around errors with
  `#[allow]` or comment-out. Read the error, check `~/.cargo/registry/src/*/<crate>-<ver>/src/...`
  for the real signature if unclear.
- `cargo fetch` downloads for ALL targets (Windows/macOS/WASM crates too — tens of MB wasted on a
  slow network). Prefer `cargo build` / `cargo test` for the host only; it fetches just what the
  Linux build needs. Never `pkill -f "cargo fetch"` from a command whose own command line contains
  that string — it kills itself; use `pkill -x cargo` or the PID instead.
- Do not add a dependency for something the standard library or an existing dep can do.
  Adding a crate = more download + compile time + supply-chain surface.

## Project layout that works

- Single crate at repo root for apps/small tools (`src/main.rs` + modules); `src/lib.rs` only when
  other crates need the code. Library logic in plain modules (`model.rs`, `metrics.rs`, `db.rs`,
  `ingest.rs`), UI in `app.rs`, `theme.rs`, `charts.rs`, `views/*.rs`.
- Pure functions for business rules (no UI, no DB, no clock in the middle) so they are unit-testable.
  Pass `now_ms` as a parameter instead of calling the clock inside logic.
- Errors: small functions return `Result<T, String>` (type alias `DbResult<T>`) or a real error enum;
  only `main`/app boot uses `expect` with a clear message. Never `unwrap()` on user data or I/O.
- `Cargo.toml` release profile for shipped binaries:
  `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = true`.
- Bump `version` in `Cargo.toml` when shipping; `env!("CARGO_PKG_VERSION")` feeds `--version` and UI.

## Tests

- `#[cfg(test)] mod tests` next to the code. Use deterministic data (fixed timestamps, fixed seed).
- Test the math/edge cases first: empty input, single trade, all wins/all losses, breakeven,
  timezone offsets, drawdown, upsert idempotency (importing the same trades twice must not duplicate).
- Temp DB tests: `std::env::temp_dir().join(format!("app_test_{}_{}.db", name, std::process::id()))`,
  remove before open. Clean up in `/tmp/opencode`, never inside the repo.

## Windows cross-build (from Linux)

```bash
rustup target list --installed        # x86_64-pc-windows-gnu already added
cargo build --release --target x86_64-pc-windows-gnu
# binary: target/x86_64-pc-windows-gnu/release/<name>.exe
```

Needs the mingw linker (`x86_64-w64-mingw32-g++`, apt package `g++-mingw-w64-x86-64`). If it is
missing, report BLOCKED with the exact failing command — never download toolchains silently.
Native Linux build always comes first; cross-build is a bonus.

## Windows-specific code that still compiles on Linux

Use `#[cfg(target_os = "windows")]` / `#[cfg(not(target_os = "windows"))]` blocks for paths and
console flags (`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`). Keep the
Windows branch tiny and obviously correct since it can only be checked by cross-compiling.

## Reporting

End with PASS / FAIL / BLOCKED per command actually run, e.g.
`cargo test` PASS (18 tests), `cargo build --release` PASS (binary 6.1M),
`cargo build --target x86_64-pc-windows-gnu` BLOCKED (mingw linker missing).
Never claim a build or test passed without running it in this session.
