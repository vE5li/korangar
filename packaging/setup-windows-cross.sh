#!/usr/bin/env bash
#
# Installs the tools needed to cross-compile the Windows executable on macOS.
# Safe to run repeatedly.
#
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$ROOT_DIR"

TOOLS_DIR="${TOOLS_DIR:-$HOME/.local/opt}"
BIN_DIR="${BIN_DIR:-$HOME/.local/bin}"
CARGO_XWIN_VERSION="${CARGO_XWIN_VERSION:-0.24.2}"
NASM_VERSION="${NASM_VERSION:-3.02}"

mkdir -p "$TOOLS_DIR" "$BIN_DIR"

TOOLCHAIN="$(rustup show active-toolchain | cut -d' ' -f1)"
RUST_HOST="$(rustc -vV | sed -n 's/^host: //p')"
SYSROOT="$(rustc --print sysroot)"

echo "==> Installing Rust target and LLVM tools for $TOOLCHAIN"
rustup target add --toolchain "$TOOLCHAIN" x86_64-pc-windows-msvc
rustup component add llvm-tools-preview --toolchain "$TOOLCHAIN"

if [[ ! -x "$TOOLS_DIR/cargo-xwin-$CARGO_XWIN_VERSION/cargo-xwin" ]] && ! command -v cargo-xwin >/dev/null 2>&1; then
    echo "==> Installing cargo-xwin $CARGO_XWIN_VERSION"
    archive="$TOOLS_DIR/cargo-xwin-$CARGO_XWIN_VERSION.tar.gz"
    curl -fL "https://github.com/rust-cross/cargo-xwin/releases/download/v$CARGO_XWIN_VERSION/cargo-xwin-v$CARGO_XWIN_VERSION.universal2-apple-darwin.tar.gz" -o "$archive"
    mkdir -p "$TOOLS_DIR/cargo-xwin-$CARGO_XWIN_VERSION"
    tar -xzf "$archive" -C "$TOOLS_DIR/cargo-xwin-$CARGO_XWIN_VERSION"
    rm -f "$archive"
fi
if [[ -x "$TOOLS_DIR/cargo-xwin-$CARGO_XWIN_VERSION/cargo-xwin" ]]; then
    ln -sf "$TOOLS_DIR/cargo-xwin-$CARGO_XWIN_VERSION/cargo-xwin" "$BIN_DIR/cargo-xwin"
fi

if [[ ! -x "$TOOLS_DIR/nasm-$NASM_VERSION/nasm-$NASM_VERSION/nasm" ]] && ! command -v nasm >/dev/null 2>&1; then
    echo "==> Installing NASM $NASM_VERSION"
    archive="$TOOLS_DIR/nasm-$NASM_VERSION.zip"
    curl -fL "https://www.nasm.us/pub/nasm/releasebuilds/$NASM_VERSION/macosx/nasm-$NASM_VERSION-macosx.zip" -o "$archive"
    rm -rf "$TOOLS_DIR/nasm-$NASM_VERSION"
    mkdir -p "$TOOLS_DIR/nasm-$NASM_VERSION"
    unzip -q -o "$archive" -d "$TOOLS_DIR/nasm-$NASM_VERSION"
    rm -f "$archive"
fi
if [[ -x "$TOOLS_DIR/nasm-$NASM_VERSION/nasm-$NASM_VERSION/nasm" ]]; then
    ln -sf "$TOOLS_DIR/nasm-$NASM_VERSION/nasm-$NASM_VERSION/nasm" "$BIN_DIR/nasm"
fi

# cargo-xwin looks for LLVM tools by name. Xcode provides a clang that can run in
# clang-cl mode, and the Rust toolchain ships LLVM's archiver and linker.
echo "==> Creating LLVM tool shims in $BIN_DIR"
ln -sf "$(xcrun -f clang)" "$BIN_DIR/clang-cl"
ln -sf "$SYSROOT/lib/rustlib/$RUST_HOST/bin/llvm-ar" "$BIN_DIR/llvm-ar"
ln -sf "$SYSROOT/lib/rustlib/$RUST_HOST/bin/rust-lld" "$BIN_DIR/lld-link"
ln -sf "$SYSROOT/lib/rustlib/$RUST_HOST/bin/rust-lld" "$BIN_DIR/rust-lld.exe"

echo
echo "Done. Make sure $BIN_DIR is in PATH, then run:"
echo "    packaging/package.sh"
