#!/usr/bin/env bash
# OMA-Zip Flatpak 빌드 (v41)
#   ./packaging/flatpak/build-flatpak.sh           빌드만
#   ./packaging/flatpak/build-flatpak.sh --install 빌드 후 로컬 설치
set -euo pipefail
cd "$(dirname "$0")/../.."

command -v flatpak-builder >/dev/null 2>&1 || {
  echo "flatpak-builder가 없습니다. 설치 예: sudo apt install flatpak-builder / sudo dnf install flatpak-builder"
  exit 1
}
if ! flatpak info org.gnome.Platform//47 >/dev/null 2>&1; then
  echo "런타임이 없습니다. 먼저 실행하세요:"
  echo "  flatpak remote-add --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo"
  echo "  flatpak install flathub org.gnome.Platform//47 org.gnome.Sdk//47 org.freedesktop.Sdk.Extension.rust-stable//24.08"
  exit 1
fi

INSTALL=""
[ "${1:-}" = "--install" ] && INSTALL="--install --user"
# shellcheck disable=SC2086
flatpak-builder --force-clean $INSTALL build-dir packaging/flatpak/com.bufflo.bufflozip.yml
echo "== Flatpak 빌드 완료 (build-dir)"
