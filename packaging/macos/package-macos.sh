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
  arm64|aarch64) ARCH_LABEL="arm64" ;;
  x86_64|amd64|x64) ARCH_LABEL="x64" ;;
  *) ARCH_LABEL="${ARCH}" ;;
esac

for bin in adm-gui adm adm-native-host; do
  if [[ ! -f "${TARGET_DIR}/${bin}" ]]; then
    echo "Missing release binary: ${TARGET_DIR}/${bin}" >&2
    exit 1
  fi
done

mkdir -p "${OUT_DIR}"
APP_DIR="${OUT_DIR}/Arham Download Manager.app"
rm -rf "${APP_DIR}"
mkdir -p "${APP_DIR}/Contents/MacOS" "${APP_DIR}/Contents/Resources"

cp "${TARGET_DIR}/adm-gui" "${APP_DIR}/Contents/MacOS/adm-gui"
cp "${TARGET_DIR}/adm" "${APP_DIR}/Contents/MacOS/adm"
cp "${TARGET_DIR}/adm-native-host" "${APP_DIR}/Contents/MacOS/adm-native-host"
chmod +x "${APP_DIR}/Contents/MacOS/adm-gui" \
         "${APP_DIR}/Contents/MacOS/adm" \
         "${APP_DIR}/Contents/MacOS/adm-native-host"

cp -R browser-extension "${APP_DIR}/Contents/Resources/browser-extension"
cp README.md LICENSE NOTICE "${APP_DIR}/Contents/Resources/"

sed "s/__VERSION__/${VERSION}/g" "${SCRIPT_DIR}/Info.plist" > "${APP_DIR}/Contents/Info.plist"

ICON_SRC=""
if [[ -f assets/icon-256.png ]]; then
  ICON_SRC="assets/icon-256.png"
elif [[ -f browser-extension/icons/icon128.png ]]; then
  ICON_SRC="browser-extension/icons/icon128.png"
fi

if command -v sips >/dev/null 2>&1 && command -v iconutil >/dev/null 2>&1 && [[ -n "${ICON_SRC}" ]]; then
  ICONSET="${OUT_DIR}/AppIcon.iconset"
  rm -rf "${ICONSET}"
  mkdir -p "${ICONSET}"
  sips -z 16 16 "${ICON_SRC}" --out "${ICONSET}/icon_16x16.png" >/dev/null
  sips -z 32 32 "${ICON_SRC}" --out "${ICONSET}/icon_16x16@2x.png" >/dev/null
  sips -z 32 32 "${ICON_SRC}" --out "${ICONSET}/icon_32x32.png" >/dev/null
  sips -z 64 64 "${ICON_SRC}" --out "${ICONSET}/icon_32x32@2x.png" >/dev/null
  sips -z 128 128 "${ICON_SRC}" --out "${ICONSET}/icon_128x128.png" >/dev/null
  sips -z 256 256 "${ICON_SRC}" --out "${ICONSET}/icon_128x128@2x.png" >/dev/null
  sips -z 256 256 "${ICON_SRC}" --out "${ICONSET}/icon_256x256.png" >/dev/null
  iconutil -c icns "${ICONSET}" -o "${APP_DIR}/Contents/Resources/AppIcon.icns"
  rm -rf "${ICONSET}"
fi

if [[ -n "${APPLE_SIGNING_IDENTITY:-}" ]] && command -v codesign >/dev/null 2>&1; then
  for bin in adm adm-native-host adm-gui; do
    codesign --force --options runtime --timestamp --sign "${APPLE_SIGNING_IDENTITY}" "${APP_DIR}/Contents/MacOS/${bin}"
  done
  codesign --force --options runtime --timestamp --sign "${APPLE_SIGNING_IDENTITY}" "${APP_DIR}"
fi

BASE_NAME="arham-download-manager-${VERSION}-macos-${ARCH_LABEL}"
TAR_PATH="${OUT_DIR}/${BASE_NAME}.tar.gz"
rm -f "${TAR_PATH}"
tar -C "${OUT_DIR}" -czf "${TAR_PATH}" "Arham Download Manager.app"
echo "Packaged: ${TAR_PATH}"

if command -v hdiutil >/dev/null 2>&1; then
  DMG_PATH="${OUT_DIR}/${BASE_NAME}.dmg"
  rm -f "${DMG_PATH}"
  hdiutil create -volname "Arham Download Manager" -srcfolder "${APP_DIR}" -ov -format UDZO "${DMG_PATH}"
  echo "Packaged: ${DMG_PATH}"
fi
