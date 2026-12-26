#!/usr/bin/env bash
# AppImage를 사용자 계정에 설치합니다 (sudo 불필요) — 내장 템플릿 (v21)
#   설치 위치 : ~/.local/opt/<앱이름>/<Product>.AppImage
#   실행 명령 : ~/.local/bin/<앱이름> 심볼릭 링크
#   앱 메뉴   : ~/.local/share/applications/<앱이름>.desktop + 아이콘
# 사용법:
#   ./install-appimage.sh [AppImage 경로]   경로 생략 시 빌드 결과에서 최신 파일 사용
#   ./install-appimage.sh --uninstall       설치한 것만 제거 (앱 데이터는 안 지움)
# 제품 이름은 src-tauri/tauri.conf.json의 productName에서 읽습니다.
set -euo pipefail
cd "$(dirname "$0")"

PRODUCT="$(sed -n 's/.*"productName"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' src-tauri/tauri.conf.json 2>/dev/null | head -1)"
[ -n "${PRODUCT:-}" ] || PRODUCT="$(basename "$(pwd)")"
APP_ID="$(printf '%s' "$PRODUCT" | tr '[:upper:]' '[:lower:]' | tr -cd 'a-z0-9._-')"
[ -n "$APP_ID" ] || APP_ID="bufflo-app"

OPT_DIR="$HOME/.local/opt/$APP_ID"
BIN_LINK="$HOME/.local/bin/$APP_ID"
DESKTOP="$HOME/.local/share/applications/$APP_ID.desktop"
ICON_BASE="$HOME/.local/share/icons/hicolor"

if [ "${1:-}" = "--uninstall" ]; then
  rm -f "$BIN_LINK" "$DESKTOP"
  rm -rf "$OPT_DIR"
  for size in 32 128 256 512; do
    rm -f "$ICON_BASE/${size}x${size}/apps/$APP_ID.png"
  done
  update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
  echo "$PRODUCT 제거 완료 (앱 데이터는 남겨 뒀습니다)"
  exit 0
fi

# --- 설치할 AppImage 찾기 ---
APPIMAGE="${1:-}"
if [ -z "$APPIMAGE" ]; then
  # CARGO_TARGET_DIR, ~/.cargo/config.toml target-dir, ~/.cache/cargo-target,
  # 프로젝트 target 순으로 ${PRODUCT}_*.AppImage 최신 파일을 찾는다.
  CANDIDATES=()
  [ -n "${CARGO_TARGET_DIR:-}" ] && CANDIDATES+=("$CARGO_TARGET_DIR")
  for cfg in "$HOME/.cargo/config.toml" "$HOME/.cargo/config"; do
    if [ -f "$cfg" ]; then
      td="$(sed -n 's/^[[:space:]]*target-dir[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$cfg" | head -1)"
      case "$td" in
        "~/"*) td="$HOME/${td#~/}" ;;
        '$HOME/'*) td="$HOME/${td#\$HOME/}" ;;
      esac
      [ -n "$td" ] && CANDIDATES+=("$td")
    fi
  done
  CANDIDATES+=("$HOME/.cache/cargo-target" "src-tauri/target" "target" ".")
  for dir in "${CANDIDATES[@]}"; do
    [ -d "$dir" ] || continue
    found="$(find "$dir" -maxdepth 4 -name "${PRODUCT}_*.AppImage" -type f -printf '%T@ %p\n' 2>/dev/null | sort -nr | head -1 | cut -d' ' -f2-)"
    if [ -n "$found" ]; then APPIMAGE="$found"; break; fi
  done
fi

if [ -z "$APPIMAGE" ] || [ ! -f "$APPIMAGE" ]; then
  echo "설치할 ${PRODUCT} AppImage를 찾지 못했습니다. 먼저 ./build-appimage.sh 로 빌드하세요." >&2
  exit 1
fi
case "$(basename "$APPIMAGE")" in
  "${PRODUCT}"_*.AppImage|"${PRODUCT}".AppImage) ;;
  *) echo "다른 앱의 AppImage입니다: $APPIMAGE (${PRODUCT} 것만 설치합니다)" >&2; exit 1 ;;
esac

mkdir -p "$OPT_DIR" "$HOME/.local/bin" "$HOME/.local/share/applications"
install -m 755 "$APPIMAGE" "$OPT_DIR/$PRODUCT.AppImage"
ln -sfn "$OPT_DIR/$PRODUCT.AppImage" "$BIN_LINK"

ICON_LINE="Icon=$APP_ID"
for size in 32 128 256 512; do
  src="src-tauri/icons/${size}x${size}.png"
  if [ -f "$src" ]; then
    mkdir -p "$ICON_BASE/${size}x${size}/apps"
    install -m 644 "$src" "$ICON_BASE/${size}x${size}/apps/$APP_ID.png"
    ICON_LINE="Icon=$ICON_BASE/${size}x${size}/apps/$APP_ID.png"
  fi
done

cat > "$DESKTOP" <<EOF
[Desktop Entry]
Type=Application
Name=$PRODUCT
Exec=$OPT_DIR/$PRODUCT.AppImage %F
$ICON_LINE
Terminal=false
Categories=Utility;
EOF
chmod 644 "$DESKTOP"
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
gtk-update-icon-cache -f "$ICON_BASE" 2>/dev/null || true

echo "$PRODUCT 설치 완료: $OPT_DIR/$PRODUCT.AppImage"
echo "실행: $APP_ID  (또는 앱 메뉴에서 $PRODUCT)"
