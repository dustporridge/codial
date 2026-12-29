#!/usr/bin/env bash
# Build and package Codial portable release for macOS (Apple Silicon / Intel).
# Usage:
#   ./packaging/build-macos.sh
#   ./packaging/build-macos.sh --skip-build

set -euo pipefail

SKIP_BUILD=0
VERSION=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --skip-build)
      SKIP_BUILD=1
      shift
      ;;
    --version)
      VERSION="${2:-}"
      shift 2
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

PACKAGING_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DESKTOP_DIR="$(cd "$PACKAGING_DIR/.." && pwd)"
REPO_ROOT="$(cd "$DESKTOP_DIR/../.." && pwd)"
SERVER_DIR="$REPO_ROOT/server"
DIST_DIR="$DESKTOP_DIR/dist"

# 1. Read version from clients/desktop/Cargo.toml if not provided
if [[ -z "$VERSION" ]]; then
  VERSION="$(sed -nE 's/^version[[:space:]]*=[[:space:]]*"([^"]+)"/\1/p' "$DESKTOP_DIR/Cargo.toml" | head -n 1)"
  if [[ -z "$VERSION" ]]; then
    echo "Error: could not parse version from $DESKTOP_DIR/Cargo.toml" >&2
    exit 1
  fi
fi

RAW_ARCH="$(uname -m)"
case "$RAW_ARCH" in
  arm64|aarch64) ARCH="arm64" ;;
  x86_64)        ARCH="x64" ;;
  *)             ARCH="$RAW_ARCH" ;;
esac

PACKAGE_NAME="Codial-v${VERSION}-macos-${ARCH}"
STAGE_DIR="$DIST_DIR/$PACKAGE_NAME"
APP_BUNDLE="$STAGE_DIR/Codial.app"
ZIP_PATH="$DIST_DIR/${PACKAGE_NAME}-portable.zip"
SHA_PATH="${ZIP_PATH}.sha256"

echo "==> Packaging $PACKAGE_NAME (portable)"

# 2. Build release binaries
if [[ "$SKIP_BUILD" -eq 0 ]]; then
  echo "==> [1/4] Building server (codial)..."
  (cd "$SERVER_DIR" && cargo build --release --locked)

  echo "==> [2/4] Building desktop (codial-desktop)..."
  (cd "$DESKTOP_DIR" && cargo build --release --locked)
else
  echo "==> Skipping cargo build (--skip-build)"
fi

SERVER_BIN="$SERVER_DIR/target/release/codial"
DESKTOP_BIN="$DESKTOP_DIR/target/release/codial-desktop"

[[ -f "$SERVER_BIN" ]]  || { echo "Missing server binary: $SERVER_BIN" >&2; exit 1; }
[[ -f "$DESKTOP_BIN" ]] || { echo "Missing desktop binary: $DESKTOP_BIN" >&2; exit 1; }

# 3. Assemble Codial.app bundle
echo "==> [3/4] Assembling Codial.app..."
mkdir -p "$DIST_DIR"
rm -rf "$STAGE_DIR" "$ZIP_PATH" "$SHA_PATH"

mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources"

cp "$DESKTOP_DIR/assets/icons/LICENSE" "$APP_BUNDLE/Contents/Resources/LICENSE-Lucide"
cp "$DESKTOP_BIN" "$APP_BUNDLE/Contents/MacOS/codial-desktop"
cp "$SERVER_BIN"  "$APP_BUNDLE/Contents/MacOS/codial"
chmod +x "$APP_BUNDLE/Contents/MacOS/codial-desktop" "$APP_BUNDLE/Contents/MacOS/codial"

cat > "$APP_BUNDLE/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>Codial</string>
  <key>CFBundleDisplayName</key>
  <string>Codial</string>
  <key>CFBundleIdentifier</key>
  <string>dev.codial.desktop</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleExecutable</key>
  <string>codial-desktop</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
EOF

if [[ -f "$REPO_ROOT/LICENSE" ]]; then
  cp "$REPO_ROOT/LICENSE" "$STAGE_DIR/LICENSE"
fi

cat > "$STAGE_DIR/README.txt" <<EOF
Codial v${VERSION} (macOS ${ARCH} Portable)
===========================================

Quick Start
-----------
1. Extract this archive and move Codial.app to /Applications (or run it directly).
2. Because this early build is unsigned, macOS Gatekeeper may block the first launch.
   If prompted, run in Terminal:
     xattr -cr /Applications/Codial.app
   (or point to wherever you extracted Codial.app) and then double-click Codial.app.

Requirements
------------
- macOS 12+ (${ARCH})
- Node.js (optional, only required when using UI Design Mode with Vite sandbox).
EOF

# 4. Compress & hash (use ditto to preserve macOS bundle metadata & permissions)
echo "==> [4/4] Creating zip archive and SHA256 checksum..."
ditto -c -k --sequesterRsrc --keepParent "$STAGE_DIR" "$ZIP_PATH"

(cd "$DIST_DIR" && shasum -a 256 "$(basename "$ZIP_PATH")" > "$(basename "$SHA_PATH")")

SIZE_HR="$(du -h "$ZIP_PATH" | awk '{print $1}')"
echo ""
echo "Done!"
echo "  Portable ZIP : $ZIP_PATH ($SIZE_HR)"
echo "  SHA256       : $SHA_PATH"
echo "  App Bundle   : $APP_BUNDLE"
