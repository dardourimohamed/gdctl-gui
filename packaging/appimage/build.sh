#!/usr/bin/env bash
# Build the AppImage. Needs appimage-builder (pip install appimage-builder) and
# the build dependencies of the normal package.
set -euo pipefail

cd "$(dirname "$0")/../.."

if ! command -v appimage-builder >/dev/null 2>&1; then
    echo "appimage-builder is missing: pip install appimage-builder" >&2
    exit 1
fi

make release metainfo
rm -rf AppDir gdctl-gui-*.AppImage
appimage-builder --recipe packaging/appimage/AppImageBuilder.yml

# The recipe runs from the recipe directory, so the output lands there too.
if [[ -f packaging/appimage/gdctl-gui-x86_64.AppImage ]]; then
    mv packaging/appimage/gdctl-gui-x86_64.AppImage ./
fi

ls -l gdctl-gui-*.AppImage
