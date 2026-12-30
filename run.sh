#!/usr/bin/env bash
# Build + launch TraderLog. Usage: ./run.sh
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
cargo run --release -- "$@"
