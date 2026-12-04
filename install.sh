#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
BIN_SRC="$SCRIPT_DIR/target/release/blinkpad"
BIN_DST="${HOME}/.local/bin/blinkpad"

if [[ ! -x "$BIN_SRC" ]]; then
  echo "Release binary not found at $BIN_SRC" >&2
  echo "Build it first with: cargo build --release" >&2
  exit 1
fi

install -d -m 0755 "${HOME}/.local/bin"
install -m 0755 "$BIN_SRC" "$BIN_DST"

echo "Installed $BIN_DST"
echo "Run: blinkpad list"
