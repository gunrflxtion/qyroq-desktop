#!/usr/bin/env bash
set -euo pipefail
source "$(dirname -- "$0")/env.sh"
cd "$QYROQ_ROOT"
if [[ "$(dpkg --print-architecture)" != amd64 ]]; then
    echo "This package requires Linux amd64." >&2
    exit 1
fi
"$QYROQ_ROOT/scripts/build.sh"
QYROQ_VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)"
QYROQ_STAGE="$(mktemp -d "$QYROQ_ROOT/.cache/deb.XXXXXX")"
trap 'rm -rf -- "$QYROQ_STAGE"' EXIT
install -Dm755 target/release/qyroq "$QYROQ_STAGE/usr/bin/qyroq"
install -Dm644 packaging/io.qyroq.Desktop.desktop "$QYROQ_STAGE/usr/share/applications/io.qyroq.Desktop.desktop"
install -Dm644 assets/io.qyroq.Desktop.svg "$QYROQ_STAGE/usr/share/icons/hicolor/scalable/apps/io.qyroq.Desktop.svg"
install -Dm644 LICENSE "$QYROQ_STAGE/usr/share/doc/qyroq/copyright"
install -Dm644 packaging/alacritty-terminal.LICENSE "$QYROQ_STAGE/usr/share/doc/qyroq/alacritty-terminal.LICENSE"
install -Dm644 README.md "$QYROQ_STAGE/usr/share/doc/qyroq/README.md"
for QYROQ_DOC in docs/*.md; do
    install -Dm644 "$QYROQ_DOC" "$QYROQ_STAGE/usr/share/doc/qyroq/$QYROQ_DOC"
done
install -d "$QYROQ_STAGE/DEBIAN" dist
QYROQ_INSTALLED_KB="$(du -sk "$QYROQ_STAGE/usr" | cut -f1)"
cat > "$QYROQ_STAGE/DEBIAN/control" <<EOF
Package: qyroq
Version: $QYROQ_VERSION
Section: devel
Priority: optional
Architecture: amd64
Maintainer: Qyroq contributors <qyroq@localhost>
Installed-Size: $QYROQ_INSTALLED_KB
Depends: libc6 (>= 2.39), libgcc-s1, libsqlite3-0 (>= 3.45), libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxrandr2, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libvulkan1, libegl1, libgl1, ca-certificates, libsecret-tools, git, fonts-dejavu-core, xdg-utils
Recommends: python3-reportlab, imagemagick, xdotool, tesseract-ocr, at-spi2-core, libglib2.0-bin, bubblewrap, xdg-desktop-portal, mesa-vulkan-drivers | vulkan-icd
Description: Native autonomous AI desktop and automation workspace
 Pure Rust Iced/wgpu desktop with native glass panels, provider profiles,
 streaming chat and full-access agents. No GTK, Electron or WebView renderer.
EOF
desktop-file-validate "$QYROQ_STAGE/usr/share/applications/io.qyroq.Desktop.desktop"
dpkg-deb --root-owner-group -Zxz -z9 --build "$QYROQ_STAGE" "dist/qyroq_${QYROQ_VERSION}_amd64.deb"
QYROQ_BYTES="$(stat -c %s "dist/qyroq_${QYROQ_VERSION}_amd64.deb")"
if (( QYROQ_BYTES > 15000000 )); then
    echo "FAIL: the package exceeds 15 MB ($QYROQ_BYTES bytes)" >&2
    exit 1
fi
sha256sum "dist/qyroq_${QYROQ_VERSION}_amd64.deb" > "dist/qyroq_${QYROQ_VERSION}_amd64.deb.sha256"
echo "PASS: .deb $QYROQ_BYTES bytes (15,000,000-byte limit)"
