#!/usr/bin/env bash
# Build the AppImage. Needs appimage-builder 1.x (pip install appimage-builder)
# and the build dependencies of the normal package.
set -euo pipefail

cd "$(dirname "$0")/../.."

if ! command -v appimage-builder >/dev/null 2>&1; then
    echo "appimage-builder is missing: pip install appimage-builder" >&2
    exit 1
fi

APP_ID=io.github.dardourimohamed.GdctlGui
VERSION=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)
export VERSION

make release metainfo

# The recipe resolves its AppDir against the working directory, which is the
# repository root, so the files the image should carry are put there.
APP_DIR=AppDir
rm -rf "$APP_DIR" gdctl-gui-*.AppImage
install -Dm755 target/release/gdctl-gui "$APP_DIR/usr/bin/gdctl-gui"
install -Dm644 "data/$APP_ID.desktop" \
    "$APP_DIR/usr/share/applications/$APP_ID.desktop"
install -Dm644 "data/icons/$APP_ID.svg" \
    "$APP_DIR/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg"
install -Dm644 "data/metainfo/$APP_ID.xml" \
    "$APP_DIR/usr/share/metainfo/$APP_ID.metainfo.xml"

appimage-builder --recipe packaging/appimage/AppImageBuilder.yml
ls -l gdctl-gui-*.AppImage
