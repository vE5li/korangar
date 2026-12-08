#!/usr/bin/env bash
#
# Builds a distributable Korangar package that contains:
#   - Korangar.app  (macOS)
#   - korangar.exe  (Windows)
#   - archive/, data.grf, rdata.grf and a README
#
# Both clients share the same data directory, so the game data is only included once.
#
# Usage (from anywhere):
#   packaging/package.sh
#
# Optional environment variables:
#   SKIP_MACOS=1                 Do not build/copy the macOS app.
#   SKIP_WINDOWS=1               Do not build/copy the Windows executable.
#   SKIP_WINDOWS_BUILD=1         Copy an already built Windows executable, but don't build it.
#   SKIP_GAME_DATA=1             Leave out data.grf/rdata.grf (small package for testing).
#   SERVER_ADDRESS=1.2.3.4       Overwrite the server address in archive/data/sclientinfo.xml.
#   SERVER_PORT=6900             Overwrite the server port in archive/data/sclientinfo.xml.
#   ZIP=0                        Only create the folder, don't create the .zip.
#   ZIP_METHOD=deflate           Compress the zip (default: store, because GRFs are compressed).
#   DATA_DIR=/path/to/data       Directory containing archive/, data.grf and rdata.grf.
#
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$ROOT_DIR"

export PATH="$HOME/.local/bin:/opt/homebrew/bin:$PATH"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' korangar/Cargo.toml | head -n 1)"
PACKAGE_NAME="${PACKAGE_NAME:-Korangar}"
WINDOWS_TARGET="${WINDOWS_TARGET:-x86_64-pc-windows-msvc}"
DXC_VERSION="${DXC_VERSION:-v1.10.2611}"
DXC_ARCHIVE_NAME="${DXC_ARCHIVE_NAME:-dxc_2026_11_26.zip}"
DXC_URL="https://github.com/microsoft/DirectXShaderCompiler/releases/download/$DXC_VERSION/$DXC_ARCHIVE_NAME"
DXC_CACHE_DIR="$SCRIPT_DIR/.cache/dxc-$DXC_VERSION"
DATA_DIR="${DATA_DIR:-$ROOT_DIR/korangar}"
DIST_DIR="$ROOT_DIR/dist"

# Build the package outside the repository. When the repository lives in iCloud
# Drive (e.g. ~/Documents), the File Provider re-adds com.apple.FinderInfo to the
# .app bundle immediately after it is removed, which makes codesign reject it.
WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/korangar-package.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT
STAGING_DIR="$WORK_DIR/$PACKAGE_NAME"
APP_DIR="$STAGING_DIR/$PACKAGE_NAME.app"

if [[ -z "$VERSION" ]]; then
    echo "error: could not read the version from korangar/Cargo.toml" >&2
    exit 1
fi

if [[ ! -d "$DATA_DIR/archive" ]]; then
    echo "error: $DATA_DIR/archive does not exist (set DATA_DIR to the directory containing archive/)" >&2
    exit 1
fi

if [[ ! -f "$DATA_DIR/archive/data/sclientinfo.xml" ]]; then
    echo "error: $DATA_DIR/archive/data/sclientinfo.xml is missing." >&2
    echo "       The server configuration is not part of the repository. Copy" >&2
    echo "       archive/data/sclientinfo.xml.dist to archive/data/sclientinfo.xml" >&2
    echo "       and enter the address of your login server there." >&2
    exit 1
fi

echo "==> Packaging $PACKAGE_NAME $VERSION"
echo "    repository: $ROOT_DIR"
echo "    data:       $DATA_DIR"
echo "    output:     $DIST_DIR"

#
# Build
#
if [[ "${SKIP_MACOS:-0}" != "1" ]]; then
    echo "==> Building macOS release"
    cargo build --release
fi

if [[ "${SKIP_WINDOWS:-0}" != "1" ]]; then
    echo "==> Building Windows release ($WINDOWS_TARGET)"

    if ! rustup target list --installed --toolchain "$(rustup show active-toolchain | cut -d' ' -f1)" | grep -qx "$WINDOWS_TARGET"; then
        echo "    installing Rust target $WINDOWS_TARGET"
        rustup target add --toolchain "$(rustup show active-toolchain | cut -d' ' -f1)" "$WINDOWS_TARGET"
    fi

    if [[ "${SKIP_WINDOWS_BUILD:-0}" != "1" ]]; then
        if ! command -v cargo-xwin >/dev/null 2>&1; then
            echo "error: cargo-xwin is required to build the Windows executable on macOS." >&2
            echo "       Install it from https://github.com/rust-cross/cargo-xwin/releases" >&2
            echo "       or set SKIP_WINDOWS=1 to build a macOS-only package." >&2
            exit 1
        fi

        cargo xwin build --release --target "$WINDOWS_TARGET"
    fi
fi

#
# Assemble the package
#
echo "==> Assembling $STAGING_DIR"
rm -rf "$DIST_DIR"
mkdir -p "$STAGING_DIR"

if [[ "${SKIP_MACOS:-0}" != "1" ]]; then
    mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"
    cp "target/release/korangar" "$APP_DIR/Contents/MacOS/korangar"
    chmod +x "$APP_DIR/Contents/MacOS/korangar"

    sed "s/__VERSION__/$VERSION/g" "$SCRIPT_DIR/macos/Info.plist" > "$APP_DIR/Contents/Info.plist"

    # Create a proper macOS .icns from the project logo. `iconutil` and `sips` ship with macOS.
    if [[ -f "$ROOT_DIR/.github/logo_with_background.png" ]] && command -v iconutil >/dev/null 2>&1; then
        ICONSET="$WORK_DIR/AppIcon.iconset"
        mkdir -p "$ICONSET"
        for size in 16 32 128 256 512; do
            sips -z "$size" "$size" "$ROOT_DIR/.github/logo_with_background.png" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
            doubled=$((size * 2))
            sips -z "$doubled" "$doubled" "$ROOT_DIR/.github/logo_with_background.png" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
        done
        iconutil -c icns "$ICONSET" -o "$APP_DIR/Contents/Resources/AppIcon.icns"
        rm -rf "$ICONSET"
    fi

    # Extended attributes such as com.apple.FinderInfo or com.apple.provenance (added by
    # Finder and iCloud Drive) make codesign reject the bundle, so strip them first.
    xattr -cr "$APP_DIR" 2>/dev/null || true

    # Ad-hoc signature. This is enough to run the app locally, but it is not notarized.
    if command -v codesign >/dev/null 2>&1; then
        if ! codesign --force --deep --sign - "$APP_DIR"; then
            echo "error: failed to sign $APP_DIR" >&2
            exit 1
        fi
        if ! codesign --verify --deep --strict "$APP_DIR"; then
            echo "error: signature verification failed for $APP_DIR" >&2
            exit 1
        fi
    fi
fi

if [[ "${SKIP_WINDOWS:-0}" != "1" ]]; then
    WINDOWS_BINARY="target/$WINDOWS_TARGET/release/korangar.exe"
    if [[ ! -f "$WINDOWS_BINARY" ]]; then
        echo "error: Windows binary not found at $WINDOWS_BINARY" >&2
        exit 1
    fi
    cp "$WINDOWS_BINARY" "$STAGING_DIR/korangar.exe"

    # wgpu uses the DirectX Shader Compiler at runtime on Windows. Ship the redistributable
    # DLLs next to the executable so players don't need a separate DXC installation.
    DXC_BIN="$DXC_CACHE_DIR/bin/x64"
    if [[ ! -f "$DXC_BIN/dxcompiler.dll" || ! -f "$DXC_BIN/dxil.dll" ]]; then
        echo "==> Downloading DirectX Shader Compiler $DXC_VERSION"
        mkdir -p "$DXC_CACHE_DIR"
        curl -fL "$DXC_URL" -o "$DXC_CACHE_DIR/dxc.zip"
        if command -v bsdtar >/dev/null 2>&1; then
            bsdtar -xf "$DXC_CACHE_DIR/dxc.zip" -C "$DXC_CACHE_DIR"
        else
            unzip -q -o "$DXC_CACHE_DIR/dxc.zip" -d "$DXC_CACHE_DIR"
        fi
        rm -f "$DXC_CACHE_DIR/dxc.zip"
    fi

    if [[ ! -f "$DXC_BIN/dxcompiler.dll" || ! -f "$DXC_BIN/dxil.dll" ]]; then
        echo "error: could not find dxcompiler.dll/dxil.dll in $DXC_BIN" >&2
        exit 1
    fi

    cp "$DXC_BIN/dxcompiler.dll" "$DXC_BIN/dxil.dll" "$STAGING_DIR/"

    mkdir -p "$STAGING_DIR/licenses/DirectXShaderCompiler"
    for license in LICENSE-LLVM.txt LICENCE-MIT.txt LICENSE-MS.txt; do
        [[ -f "$DXC_CACHE_DIR/$license" ]] && cp "$DXC_CACHE_DIR/$license" "$STAGING_DIR/licenses/DirectXShaderCompiler/"
    done
fi

if [[ -f "$ROOT_DIR/LICENSE.md" ]]; then
    mkdir -p "$STAGING_DIR/licenses"
    cp "$ROOT_DIR/LICENSE.md" "$STAGING_DIR/licenses/Korangar-LICENSE.md"
fi

echo "==> Copying game data"
cp -R "$DATA_DIR/archive" "$STAGING_DIR/archive"

if [[ "${SKIP_GAME_DATA:-0}" != "1" ]]; then
    for grf in data.grf rdata.grf; do
        if [[ ! -f "$DATA_DIR/$grf" ]]; then
            echo "error: $DATA_DIR/$grf is missing (set SKIP_GAME_DATA=1 to package without game data)" >&2
            exit 1
        fi
        # Hard links avoid copying several gigabytes while the package is being assembled.
        cp -l "$DATA_DIR/$grf" "$STAGING_DIR/$grf" 2>/dev/null || cp "$DATA_DIR/$grf" "$STAGING_DIR/$grf"
    done
fi

# Optionally point the client at a different login server.
if [[ -n "${SERVER_ADDRESS:-}" ]]; then
    python3 - "$STAGING_DIR/archive/data/sclientinfo.xml" "$SERVER_ADDRESS" "${SERVER_PORT:-}" <<'PY'
import re
import sys

path, address, port = sys.argv[1], sys.argv[2], sys.argv[3]
with open(path, "r", encoding="latin-1") as file:
    contents = file.read()

contents = re.sub(r"<address>.*?</address>", f"<address>{address}</address>", contents, count=1)
if port:
    contents = re.sub(r"<port>.*?</port>", f"<port>{port}</port>", contents, count=1)

with open(path, "w", encoding="latin-1") as file:
    file.write(contents)
PY
fi

cat > "$STAGING_DIR/README.txt" <<EOF
$PACKAGE_NAME $VERSION
=====================

Keep all files and folders together. The client loads archive/, data.grf and
rdata.grf from this folder, so do not move the .app or .exe somewhere else on
their own.

macOS
-----
1. Open $PACKAGE_NAME.app.
2. The first time, macOS may refuse to start it because it is not notarized.
   Right-click (or Control-click) $PACKAGE_NAME.app, choose "Open" and confirm.
   Alternatively, run this once in Terminal, from this folder:

       xattr -dr com.apple.quarantine $PACKAGE_NAME.app

This build is for Apple Silicon (arm64) Macs.

Windows
-------
1. Open korangar.exe. Keep dxcompiler.dll and dxil.dll in the same folder;
   the client needs them to compile its shaders.
2. Windows SmartScreen may warn that the app is unrecognized. Click
   "More info" -> "Run anyway".

Server
------
The login server is configured in archive/data/sclientinfo.xml. Edit the
<address> and <port> entries there to use a different server.

Licenses
--------
Third-party license notices are in the licenses/ folder.
EOF

echo "==> Package assembled at $STAGING_DIR"

if [[ "${ZIP:-1}" == "0" ]]; then
    mkdir -p "$DIST_DIR"
    rm -rf "$DIST_DIR/$PACKAGE_NAME"
    mv "$STAGING_DIR" "$DIST_DIR/$PACKAGE_NAME"
    echo "==> Done: $DIST_DIR/$PACKAGE_NAME"
fi

if [[ "${ZIP:-1}" != "0" ]]; then
    ZIP_NAME="$PACKAGE_NAME-$VERSION.zip"
    echo "==> Creating $ZIP_NAME"
    rm -f "$WORK_DIR/$ZIP_NAME"
    if [[ "${ZIP_METHOD:-store}" == "deflate" ]]; then
        (cd "$WORK_DIR" && zip -X -r -y -q "$ZIP_NAME" "$PACKAGE_NAME")
    else
        # The GRF archives are already compressed internally, so storing them
        # makes packaging dramatically faster without a meaningful size loss.
        # -X drops extended attributes (including FinderInfo) so the app's
        # signature stays valid after unzipping.
        (cd "$WORK_DIR" && zip -X -0 -r -y -q "$ZIP_NAME" "$PACKAGE_NAME")
    fi

    mkdir -p "$DIST_DIR"
    mv "$WORK_DIR/$ZIP_NAME" "$DIST_DIR/$ZIP_NAME"
    echo "==> Done: $DIST_DIR/$ZIP_NAME ($(du -h "$DIST_DIR/$ZIP_NAME" | cut -f1))"
fi
