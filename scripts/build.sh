#!/bin/sh
# Release build with local paths stripped from the binary (no $HOME, username or checkout path inside the .app).
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
CARGO_HOME=${CARGO_HOME:-$HOME/.cargo}
export PATH="$CARGO_HOME/bin:$PATH"
# `cc` may not be a C compiler on every machine: use Apple clang on macOS.
if [ "$(uname)" = Darwin ]; then
  export CC=/usr/bin/clang CXX=/usr/bin/clang++ CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER=/usr/bin/clang CARGO_TARGET_X86_64_APPLE_DARWIN_LINKER=/usr/bin/clang
fi
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$CARGO_HOME/registry/src=/cargo --remap-path-prefix=$CARGO_HOME/git=/cargo-git --remap-path-prefix=$ROOT=/voxa --remap-path-prefix=$HOME=/home"
cd "$ROOT"
npx tauri build "$@"
# Fail the build if a local path slipped through.
BIN="${CARGO_TARGET_DIR:-$ROOT/src-tauri/target}/release/voxa"
if strings -a "$BIN" | grep -q -e "$HOME" -e "$(id -un)"; then
  echo "ERROR: local path or username found in $BIN" >&2
  exit 1
fi
echo "OK: no local paths in $BIN"
