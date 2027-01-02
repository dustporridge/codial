#!/usr/bin/env bash
# Build, sign (ad-hoc), verify, and package Codial portable release for macOS (Apple Silicon / Intel).
# Usage:
#   ./clients/desktop/packaging/build-macos.sh
#   ./clients/desktop/packaging/build-macos.sh --skip-build
#   ./clients/desktop/packaging/build-macos.sh --skip-verify
#   ./clients/desktop/packaging/build-macos.sh --version 0.1.0

set -euo pipefail

SKIP_BUILD=0
SKIP_VERIFY=0
VERSION=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --skip-build)
      SKIP_BUILD=1
      shift
      ;;
    --skip-verify)
      SKIP_VERIFY=1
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

parse_cargo_version() {
  local toml="$1"
  [[ -f "$toml" ]] || { echo "Cargo.toml not found: $toml" >&2; exit 1; }
  local ver
  ver="$(sed -nE 's/^version[[:space:]]*=[[:space:]]*"([^"]+)"/\1/p' "$toml" | head -n 1)"
  [[ -n "$ver" ]] || { echo "Error: could not parse version from $toml" >&2; exit 1; }
  echo "$ver"
}

# 1. Verify version consistency across desktop, server, and optional --version
DESKTOP_VERSION="$(parse_cargo_version "$DESKTOP_DIR/Cargo.toml")"
SERVER_VERSION="$(parse_cargo_version "$SERVER_DIR/app/Cargo.toml")"

if [[ "$DESKTOP_VERSION" != "$SERVER_VERSION" ]]; then
  echo "Error: version mismatch: clients/desktop/Cargo.toml ($DESKTOP_VERSION) != server/app/Cargo.toml ($SERVER_VERSION)" >&2
  exit 1
fi

if [[ -z "$VERSION" ]]; then
  VERSION="$DESKTOP_VERSION"
else
  NORMALIZED="${VERSION#v}"
  if [[ "$NORMALIZED" != "$DESKTOP_VERSION" ]]; then
    echo "Error: --version ($NORMALIZED) != Cargo.toml ($DESKTOP_VERSION). Update both Cargo.toml files before releasing." >&2
    exit 1
  fi
  VERSION="$NORMALIZED"
fi

RAW_ARCH="$(uname -m)"
case "$RAW_ARCH" in
  arm64|aarch64) ARCH="arm64" ;;
  x86_64)        ARCH="x64" ;;
  *)             ARCH="$RAW_ARCH" ;;
esac

export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-12.0}"

PACKAGE_NAME="Codial-v${VERSION}-macos-${ARCH}"
STAGE_DIR="$DIST_DIR/$PACKAGE_NAME"
APP_BUNDLE="$STAGE_DIR/Codial.app"
ZIP_PATH="$DIST_DIR/${PACKAGE_NAME}-portable.zip"
SHA_PATH="${ZIP_PATH}.sha256"

echo "==> Packaging $PACKAGE_NAME (portable, MACOSX_DEPLOYMENT_TARGET=$MACOSX_DEPLOYMENT_TARGET)"
echo "    Version verified: desktop=$DESKTOP_VERSION, server=$SERVER_VERSION"

# 2. Build release binaries
if [[ "$SKIP_BUILD" -eq 0 ]]; then
  echo "==> [1/5] Building server (codial)..."
  (cd "$SERVER_DIR" && cargo build --release --locked)

  echo "==> [2/5] Building desktop (codial-desktop)..."
  (cd "$DESKTOP_DIR" && cargo build --release --locked)
else
  echo "==> Skipping cargo build (--skip-build)"
fi

SERVER_BIN="$SERVER_DIR/target/release/codial"
DESKTOP_BIN="$DESKTOP_DIR/target/release/codial-desktop"

[[ -f "$SERVER_BIN" ]]  || { echo "Missing server binary: $SERVER_BIN" >&2; exit 1; }
[[ -f "$DESKTOP_BIN" ]] || { echo "Missing desktop binary: $DESKTOP_BIN" >&2; exit 1; }

# 3. Assemble Codial.app bundle & ad-hoc sign
echo "==> [3/5] Assembling and signing Codial.app..."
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
  <string>${MACOSX_DEPLOYMENT_TARGET}</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
EOF

# Ad-hoc sign so Apple Silicon does not SIGKILL unsigned Mach-O binaries
codesign --force --deep --sign - "$APP_BUNDLE"
codesign --verify --deep --strict "$APP_BUNDLE"

if [[ -f "$REPO_ROOT/LICENSE" ]]; then
  cp "$REPO_ROOT/LICENSE" "$STAGE_DIR/LICENSE"
fi

cat > "$STAGE_DIR/README.txt" <<EOF
Codial v${VERSION} (macOS ${ARCH} Portable)
===========================================

Quick Start
-----------
1. Extract this archive and move Codial.app to /Applications (or run it directly).
2. Because this build uses an ad-hoc signature (not Apple notarized), macOS Gatekeeper may block the first launch.
   If prompted, run in Terminal:
     xattr -cr /Applications/Codial.app
   (or point to wherever you extracted Codial.app) and then double-click Codial.app.

Data & Storage
--------------
- App config & managed workspaces: ~/.codial/
- Default new project folder:      ~/CodialProjects/

Requirements
------------
- macOS ${MACOSX_DEPLOYMENT_TARGET}+ (${ARCH})
- Node.js (optional, only required when using UI Design Mode with Vite sandbox).
EOF

# 4. Self-verification (version check, otool -L audit, out-of-tree /api/health smoke test)
if [[ "$SKIP_VERIFY" -eq 0 ]]; then
  echo "==> [4/5] Verifying packaged bundle..."

  STAGED_DESKTOP="$APP_BUNDLE/Contents/MacOS/codial-desktop"
  STAGED_SERVER="$APP_BUNDLE/Contents/MacOS/codial"

  # 4a. Server --version check
  CLI_VER="$("$STAGED_SERVER" --version)"
  if [[ "$CLI_VER" != *"$VERSION"* ]]; then
    echo "Error: server --version mismatch. Expected '$VERSION', got: '$CLI_VER'" >&2
    exit 1
  fi
  echo "    [ok] server --version: $CLI_VER"

  # 4b. Dynamic library dependency audit (forbid Homebrew / local dev libraries)
  for bin in "$STAGED_DESKTOP" "$STAGED_SERVER"; do
    BAD_DEPS="$(otool -L "$bin" | tail -n +2 | awk '{print $1}' | grep -E '^(/opt/homebrew/|/usr/local/|/Users/)' || true)"
    if [[ -n "$BAD_DEPS" ]]; then
      echo "Error: non-system dynamic library dependency in $(basename "$bin"):" >&2
      echo "$BAD_DEPS" >&2
      exit 1
    fi
  done
  echo "    [ok] otool -L dependency audit passed"

  # 4c. Out-of-tree /api/health smoke test with isolated CODIAL_HOME
  SMOKE_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/codial-smoke.XXXXXX")"
  SMOKE_PID=""
  cleanup_smoke() {
    if [[ -n "$SMOKE_PID" ]] && kill -0 "$SMOKE_PID" 2>/dev/null; then
      kill "$SMOKE_PID" 2>/dev/null || true
      wait "$SMOKE_PID" 2>/dev/null || true
    fi
    rm -rf "$SMOKE_ROOT"
  }
  trap cleanup_smoke EXIT

  mkdir -p "$SMOKE_ROOT/home"
  cp "$STAGED_SERVER" "$SMOKE_ROOT/codial"
  SMOKE_PORT="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')"

  (
    cd "$SMOKE_ROOT"
    CODIAL_HOME="$SMOKE_ROOT/home" "$SMOKE_ROOT/codial" serve --port "$SMOKE_PORT" --no-static >/dev/null 2>&1
  ) &
  SMOKE_PID=$!

  READY=0
  for _ in $(seq 1 30); do
    sleep 0.5
    if ! kill -0 "$SMOKE_PID" 2>/dev/null; then
      echo "Error: smoke test server exited prematurely" >&2
      exit 1
    fi
    if curl -sf "http://127.0.0.1:${SMOKE_PORT}/api/health" >/dev/null; then
      READY=1
      break
    fi
  done
  if [[ "$READY" -ne 1 ]]; then
    echo "Error: smoke test timed out waiting for /api/health" >&2
    exit 1
  fi
  echo "    [ok] Out-of-tree /api/health smoke test passed (port $SMOKE_PORT)"
  cleanup_smoke
  trap - EXIT
else
  echo "==> [4/5] Skipping verification (--skip-verify)"
fi

# 5. Compress & hash (use ditto to preserve macOS bundle metadata & permissions)
echo "==> [5/5] Creating zip archive and SHA256 checksum..."
ditto -c -k --sequesterRsrc --keepParent "$STAGE_DIR" "$ZIP_PATH"

(cd "$DIST_DIR" && shasum -a 256 "$(basename "$ZIP_PATH")" > "$(basename "$SHA_PATH")")

SIZE_HR="$(du -h "$ZIP_PATH" | awk '{print $1}')"
echo ""
echo "Done!"
echo "  Portable ZIP : $ZIP_PATH ($SIZE_HR)"
echo "  SHA256       : $SHA_PATH"
echo "  App Bundle   : $APP_BUNDLE"
