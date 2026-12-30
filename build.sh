#!/usr/bin/env bash
# Build TraderLog release binary (Linux native). Usage: ./build.sh
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release "$@"
BIN="target/release/traderlog"
if [[ -x "$BIN" ]]; then
  echo "PASS  built $BIN ($(du -h "$BIN" | cut -f1))"
else
  echo "FAIL  $BIN not found"
  exit 1
fi
