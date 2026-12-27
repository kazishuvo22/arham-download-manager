#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
cd "${REPO_ROOT}"

VERSION="${1:-}"
ARCH="${2:-$(uname -m)}"
TARGET_DIR="${TARGET_DIR:-target/release}"
OUT_DIR="${OUT_DIR:-dist}"

if [[ -z "${VERSION}" ]]; then
  VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)"
  VERSION="${VERSION:-0.1.0}"
fi

case "${ARCH}" in
  x86_64|amd64|x64)
    ARCH_LABEL="x64"
    DEB_ARCH="amd64"
    ;;
  aarch64|arm64)
    ARCH_LABEL="arm64"
    DEB_ARCH="arm64"
    ;;
  *)
    ARCH_LABEL="${ARCH}"
    DEB_ARCH="${ARCH}"
    ;;
esac

for bin in adm-gui adm adm-native-host; do
  if [[ ! -f "${TARGET_DIR}/${bin}" ]]; then
    echo "Missing release binary: ${TARGET_DIR}/${bin}" >&2
    exit 1
  fi
done

mkdir -p "${OUT_DIR}"
PKG_NAME="arham-download-manager-${VERSION}-linux-${ARCH_LABEL}"
STAGE_DIR="${OUT_DIR}/${PKG_NAME}"
rm -rf "${STAGE_DIR}"
mkdir -p "${STAGE_DIR}"

cp "${TARGET_DIR}/adm-gui" "${TARGET_DIR}/adm" "${TARGET_DIR}/adm-native-host" "${STAGE_DIR}/"
chmod +x "${STAGE_DIR}/adm-gui" "${STAGE_DIR}/adm" "${STAGE_DIR}/adm-native-host"
cp "${SCRIPT_DIR}/arham-download-manager.desktop" "${STAGE_DIR}/"
cp browser-extension/icons/icon128.png "${STAGE_DIR}/arham-download-manager.png"
cp assets/icon-256.png "${STAGE_DIR}/arham-download-manager-256.png"
cp assets/icon.svg "${STAGE_DIR}/arham-download-manager.svg"
cp -R browser-extension "${STAGE_DIR}/browser-extension"
cp README.md LICENSE NOTICE "${STAGE_DIR}/"

cat > "${STAGE_DIR}/install.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="${HOME}/.local/bin"
APP_DIR="${HOME}/.local/share/applications"
ICON_DIR="${HOME}/.local/share/icons/hicolor/128x128/apps"
ICON_256_DIR="${HOME}/.local/share/icons/hicolor/256x256/apps"
ICON_SVG_DIR="${HOME}/.local/share/icons/hicolor/scalable/apps"
EXT_DIR="${HOME}/.local/share/arham-download-manager/browser-extension"

mkdir -p "${BIN_DIR}" "${APP_DIR}" "${ICON_DIR}" "${ICON_256_DIR}" "${ICON_SVG_DIR}" "$(dirname "${EXT_DIR}")"
install -m 755 "${SRC}/adm-gui" "${SRC}/adm" "${SRC}/adm-native-host" "${BIN_DIR}/"
install -m 644 "${SRC}/arham-download-manager.desktop" "${APP_DIR}/"
install -m 644 "${SRC}/arham-download-manager.png" "${ICON_DIR}/"
install -m 644 "${SRC}/arham-download-manager-256.png" "${ICON_256_DIR}/arham-download-manager.png"
install -m 644 "${SRC}/arham-download-manager.svg" "${ICON_SVG_DIR}/"
rm -rf "${EXT_DIR}"
cp -R "${SRC}/browser-extension" "${EXT_DIR}"

AUTOSTART_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/autostart"
mkdir -p "${AUTOSTART_DIR}"
cat > "${AUTOSTART_DIR}/arham-download-manager.desktop" <<AUTOSTART_EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=Arham Download Manager
Comment=Lightweight multi-threaded download manager
Exec="${BIN_DIR}/adm-gui" --autostart
Icon=arham-download-manager
Terminal=false
Categories=Network;FileTransfer;
StartupWMClass=adm-gui
X-GNOME-Autostart-enabled=true
AUTOSTART_EOF

if [[ -n "${1:-}" ]]; then
  "${BIN_DIR}/adm-native-host" --install --extension-id "$1"
else
  "${BIN_DIR}/adm-native-host" --install
fi
echo "Installed Arham Download Manager to ${BIN_DIR}"
EOF
chmod +x "${STAGE_DIR}/install.sh"

cat > "${STAGE_DIR}/uninstall.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
BIN_DIR="${HOME}/.local/bin"
if [[ -x "${BIN_DIR}/adm-native-host" ]]; then
  "${BIN_DIR}/adm-native-host" --uninstall || true
fi
rm -f "${BIN_DIR}/adm-gui" "${BIN_DIR}/adm" "${BIN_DIR}/adm-native-host"
rm -f "${HOME}/.local/share/applications/arham-download-manager.desktop"
rm -f "${HOME}/.local/share/icons/hicolor/128x128/apps/arham-download-manager.png"
rm -f "${HOME}/.local/share/icons/hicolor/256x256/apps/arham-download-manager.png"
rm -f "${HOME}/.local/share/icons/hicolor/scalable/apps/arham-download-manager.svg"
rm -f "${XDG_CONFIG_HOME:-${HOME}/.config}/autostart/arham-download-manager.desktop"
rm -rf "${HOME}/.local/share/arham-download-manager/browser-extension"
DATA_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}/arham-download-manager"
if [[ "${1:-}" == "--remove-user-data" ]]; then
  rm -f "${DATA_DIR}/state.db" "${DATA_DIR}/state.db-wal" "${DATA_DIR}/state.db-shm" "${DATA_DIR}/gui_settings.json" "${DATA_DIR}/ipc_endpoint.json" "${DATA_DIR}/adm_gui.lock"
  rmdir "${DATA_DIR}" 2>/dev/null || true
  echo "Uninstalled Arham Download Manager and removed user data."
else
  rm -f "${DATA_DIR}/ipc_endpoint.json" "${DATA_DIR}/adm_gui.lock"
  echo "Uninstalled Arham Download Manager. User data in ${DATA_DIR} was kept."
fi
EOF
chmod +x "${STAGE_DIR}/uninstall.sh"

TAR_PATH="${OUT_DIR}/${PKG_NAME}.tar.gz"
rm -f "${TAR_PATH}"
tar -C "${OUT_DIR}" -czf "${TAR_PATH}" "${PKG_NAME}"
echo "Packaged: ${TAR_PATH}"

if command -v dpkg-deb >/dev/null 2>&1; then
  DEB_ROOT="${OUT_DIR}/deb-build-${PKG_NAME}"
  rm -rf "${DEB_ROOT}"
  mkdir -p "${DEB_ROOT}/DEBIAN" \
           "${DEB_ROOT}/usr/bin" \
           "${DEB_ROOT}/usr/share/applications" \
           "${DEB_ROOT}/usr/share/icons/hicolor/128x128/apps" \
           "${DEB_ROOT}/usr/share/icons/hicolor/256x256/apps" \
           "${DEB_ROOT}/usr/share/icons/hicolor/scalable/apps" \
           "${DEB_ROOT}/usr/share/arham-download-manager"

  install -m 755 "${TARGET_DIR}/adm-gui" "${TARGET_DIR}/adm" "${TARGET_DIR}/adm-native-host" "${DEB_ROOT}/usr/bin/"
  install -m 644 "${SCRIPT_DIR}/arham-download-manager.desktop" "${DEB_ROOT}/usr/share/applications/"
  install -m 644 browser-extension/icons/icon128.png "${DEB_ROOT}/usr/share/icons/hicolor/128x128/apps/arham-download-manager.png"
  install -m 644 assets/icon-256.png "${DEB_ROOT}/usr/share/icons/hicolor/256x256/apps/arham-download-manager.png"
  install -m 644 assets/icon.svg "${DEB_ROOT}/usr/share/icons/hicolor/scalable/apps/arham-download-manager.svg"
  cp -R browser-extension "${DEB_ROOT}/usr/share/arham-download-manager/browser-extension"

  cat > "${DEB_ROOT}/DEBIAN/control" <<EOF
Package: arham-download-manager
Version: ${VERSION}
Section: net
Priority: optional
Architecture: ${DEB_ARCH}
Depends: libc6, libgtk-3-0, libayatana-appindicator3-1 | libappindicator3-1
Maintainer: Arham Download Manager Contributors
Description: Lightweight multi-threaded download manager
 Pure native Rust download manager with dynamic work-stealing HTTP range
 segmentation, HLS support, and browser native messaging integration.
EOF

  DEB_PATH="${OUT_DIR}/arham-download-manager_${VERSION}_${DEB_ARCH}.deb"
  rm -f "${DEB_PATH}"
  dpkg-deb --build --root-owner-group "${DEB_ROOT}" "${DEB_PATH}"
  rm -rf "${DEB_ROOT}"
  echo "Packaged: ${DEB_PATH}"
fi

if command -v appimagetool >/dev/null 2>&1; then
  APPDIR="${OUT_DIR}/${PKG_NAME}.AppDir"
  rm -rf "${APPDIR}"
  mkdir -p "${APPDIR}/usr/bin" "${APPDIR}/usr/share/applications" "${APPDIR}/usr/share/icons/hicolor/128x128/apps"
  install -m 755 "${TARGET_DIR}/adm-gui" "${TARGET_DIR}/adm" "${TARGET_DIR}/adm-native-host" "${APPDIR}/usr/bin/"
  install -m 644 "${SCRIPT_DIR}/arham-download-manager.desktop" "${APPDIR}/arham-download-manager.desktop"
  install -m 644 browser-extension/icons/icon128.png "${APPDIR}/arham-download-manager.png"
  ln -sf usr/bin/adm-gui "${APPDIR}/AppRun"
  APPIMAGE_PATH="${OUT_DIR}/${PKG_NAME}.AppImage"
  appimagetool "${APPDIR}" "${APPIMAGE_PATH}"
  rm -rf "${APPDIR}"
  echo "Packaged: ${APPIMAGE_PATH}"
fi
