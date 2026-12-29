#!/usr/bin/env bash
# OMA-Zip v41: deb / rpm / AppImage 패키지 빌드
#
#   ./build-packages.sh            deb + rpm + AppImage 전부
#   ./build-packages.sh deb        deb만
#   ./build-packages.sh rpm        rpm만 (Fedora/openSUSE 등, rpmbuild 필요)
#   ./build-packages.sh appimage   AppImage만 (기존 build-appimage.sh와 동일 경로)
#
# 결과물은 src-tauri/target/release/bundle/ 아래에 생긴다.
# Flatpak은 packaging/flatpak/ 의 매니페스트와 build-flatpak.sh 를 쓴다.
set -euo pipefail
cd "$(dirname "$0")"

TARGETS="${1:-deb,rpm,appimage}"
case "$TARGETS" in
  deb|rpm|appimage|deb,rpm,appimage) ;;
  *) echo "사용법: $0 [deb|rpm|appimage]  (기본: 전부)"; exit 1 ;;
esac

if ! cargo tauri --version >/dev/null 2>&1; then
  echo "cargo-tauri가 없습니다. 설치: cargo install tauri-cli --version '^2'"
  exit 1
fi
case ",$TARGETS," in
  *,rpm,*)
    command -v rpmbuild >/dev/null 2>&1 || {
      echo "rpm 빌드에는 rpmbuild가 필요합니다 (Fedora: sudo dnf install rpm-build / Debian: sudo apt install rpm)"
      exit 1
    }
    ;;
esac

echo "== OMA-Zip 패키지 빌드: $TARGETS"
cargo tauri build --bundles "$TARGETS" --verbose 2>&1 | tee build-packages.log
echo "== 완료. 결과물:"
find src-tauri/target/release/bundle -maxdepth 2 -type f \
  \( -name '*.deb' -o -name '*.rpm' -o -name '*.AppImage' \) -print 2>/dev/null || true
