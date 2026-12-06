#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT_DIR"

VERSION_SUFFIX=""
if [ -n "${VNDB_GUI_VERSION:-}" ]; then
  VERSION_SUFFIX="-${VNDB_GUI_VERSION}"
fi
mkdir -p release

# CPUI 分发指南建议的 release 配置：fat LTO、单 codegen unit、剥离符号
export CARGO_PROFILE_RELEASE_LTO=fat
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
export CARGO_PROFILE_RELEASE_STRIP=true

echo "[1/2] Building release..."
cargo build --release --locked --bin vndb-gui --manifest-path app/Cargo.toml --target-dir app/target

echo "[2/2] Copying portable binary to release..."
BIN="app/target/release/vndb-gui"
if [ ! -f "$BIN" ]; then
  echo "ERROR: Binary not found: $BIN" >&2
  exit 1
fi
cp "$BIN" "release/VNDB-GUI${VERSION_SUFFIX}"
chmod +x "release/VNDB-GUI${VERSION_SUFFIX}"

echo
echo "========================================================"
echo "SUCCESS! Built: release/VNDB-GUI${VERSION_SUFFIX}"
echo "========================================================"
