#!/usr/bin/env bash
# bufflo-template: build-release v3
# cargo build --release 로 AppImage 없이 실행 파일만 빠르게 빌드 (OMA-Zip 내장 템플릿)
#
#   ./build-release.sh            cargo build --release 만
#   ./build-release.sh --run      빌드 후 만든 실행 파일 바로 실행
#   ./build-release.sh --run-only 빌드 없이 가장 최근 release 실행 파일 실행
#                                 (예: cargo build --release && ./build-release.sh --run-only)
#
# AppImage 포장(squashfs 압축) 과정이 없어 테스트 빌드가 빠릅니다.
# 배포용은 build-appimage.sh 를 쓰세요.
#
# v2: 실행 파일을 못 찾던 문제 수정.
#   - target 폴더를 한 곳만 보지 않고 전부 찾는다: cargo metadata의
#     target_directory, CARGO_TARGET_DIR, ~/.cargo/config.toml의 target-dir,
#     ~/.cache/cargo-target, ./target, ../target 등.
#     (빌드는 공유 target에 됐는데 스크립트는 src-tauri/target만 봐서
#      "release 실행 파일을 못 찾았어요"가 나던 경우 대응)
#   - 실행 파일 이름도 패키지 이름만 보지 않는다: cargo metadata의
#     bin 타깃 이름, [[bin]] name, tauri.conf.json의 productName/
#     mainBinaryName, 패키지 이름의 -/_ 변형까지 전부 후보로 본다.
# v3: AppImage(OMA-Zip) 안에서 실행하면 마운트(/tmp/.mount_*)를 가리키는
#   환경변수(GTK_IM_MODULE_FILE 등)를 물려받아 자식 앱이
#   "Gtk-WARNING: .../im-fcitx5.so: 열 수 없습니다 /
#    Loading IM context type 'fcitx' failed" 경고를 냈다.
#   실행 전에 마운트 경로만 걷어내 시스템 입력기 모듈을 쓰게 한다.
set -euo pipefail
cd "$(dirname "$0")"

RUN=0
RUN_ONLY=0
for arg in "$@"; do
  case "$arg" in
    --run) RUN=1 ;;
    --run-only) RUN=1; RUN_ONLY=1 ;;
    -h|--help) sed -n '2,20p' "$0"; exit 0 ;;
    *) echo "모르는 옵션: $arg (--run / --run-only)"; exit 1 ;;
  esac
done

# Tauri 프로젝트면 src-tauri 안쪽에서 빌드한다.
# (이 스크립트가 src-tauri 안에 만들어진 경우엔 그대로 둔다)
ROOT="$(pwd)"
if [ ! -f Cargo.toml ] && [ -f src-tauri/Cargo.toml ]; then
  cd src-tauri
fi
if [ ! -f Cargo.toml ]; then
  echo "Cargo.toml 을 못 찾았어요: $(pwd)" >&2
  exit 1
fi
PROJ="$(pwd)"

if [ "$RUN_ONLY" = "0" ]; then
  echo "실행: cargo build --release   (폴더: $PROJ)"
  cargo build --release
fi

# ---- 후보 실행 파일 이름 모으기 ----
NAMES=()
add_name() {
  local n="${1:-}"
  [ -n "$n" ] || return 0
  local x
  for x in "${NAMES[@]:-}"; do [ "$x" = "$n" ] && return 0; done
  NAMES+=("$n")
}

# 1) cargo metadata: bin 타깃 이름이 실제 실행 파일 이름이다 (가장 정확).
META_TARGET=""
if command -v python3 >/dev/null 2>&1; then
  META_OUT="$(cargo metadata --format-version 1 --no-deps 2>/dev/null | python3 -c '
import json, sys
try:
    d = json.load(sys.stdin)
except Exception:
    sys.exit(0)
print("TARGET\t" + d.get("target_directory", ""))
for p in d.get("packages", []):
    for t in p.get("targets", []):
        if "bin" in t.get("kind", []):
            print("BIN\t" + t.get("name", ""))
' 2>/dev/null || true)"
  while IFS=$'\t' read -r kind val; do
    case "$kind" in
      TARGET) META_TARGET="$val" ;;
      BIN) add_name "$val" ;;
    esac
  done <<< "${META_OUT:-}"
fi

# 2) Cargo.toml: [[bin]] name, [package] name (+ -/_ 변형)
while IFS= read -r n; do add_name "$n"; done < <(
  awk '
    /^\[\[bin\]\]/ { sec="bin"; next }
    /^\[package\]/ { sec="pkg"; next }
    /^\[/ { sec=""; next }
    sec != "" && /^name[[:space:]]*=/ {
      sub(/^[^"]*"/, ""); sub(/".*$/, ""); print; sec=""
    }' Cargo.toml 2>/dev/null || true
)
# 3) tauri.conf.json: productName / mainBinaryName
for conf in tauri.conf.json "$ROOT/src-tauri/tauri.conf.json" "$ROOT/tauri.conf.json"; do
  [ -f "$conf" ] || continue
  while IFS= read -r n; do add_name "$n"; done < <(
    sed -n 's/.*"\(productName\|mainBinaryName\)"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\2/p' "$conf" 2>/dev/null || true
  )
done
# -/_ 변형 추가
BASE_NAMES=("${NAMES[@]:-}")
for n in "${BASE_NAMES[@]:-}"; do
  [ -n "$n" ] || continue
  add_name "${n//-/_}"
  add_name "${n//_/-}"
done

# ---- 후보 release 폴더 모으기 ----
DIRS=()
add_dir() {
  local d="${1:-}"
  [ -n "$d" ] || return 0
  case "$d" in /*) ;; *) d="$PROJ/$d" ;; esac
  local x
  for x in "${DIRS[@]:-}"; do [ "$x" = "$d" ] && return 0; done
  DIRS+=("$d")
}
# ~/.cargo/config.toml(.cargo/config)의 [build] target-dir
config_target_dir() {
  local f="$1"
  [ -f "$f" ] || return 0
  awk '
    /^\[build\]/ { inb=1; next }
    /^\[/ { inb=0 }
    inb && /^[[:space:]]*target-dir[[:space:]]*=/ {
      sub(/^[^"]*"/, ""); sub(/".*$/, ""); print; exit
    }' "$f" 2>/dev/null || true
}
add_dir "${META_TARGET:+$META_TARGET/release}"
add_dir "${CARGO_TARGET_DIR:+$CARGO_TARGET_DIR/release}"
for cfg in "$HOME/.cargo/config.toml" "$HOME/.cargo/config" \
           "$PROJ/.cargo/config.toml" "$ROOT/.cargo/config.toml"; do
  td="$(config_target_dir "$cfg")"
  [ -n "${td:-}" ] && add_dir "${td/#\~/$HOME}/release"
done
add_dir "$HOME/.cache/cargo-target/release"
add_dir "$PROJ/target/release"
add_dir "$ROOT/target/release"
add_dir "$ROOT/src-tauri/target/release"
add_dir "$(dirname "$PROJ")/target/release"

echo "실행 파일 후보 이름: ${NAMES[*]:-(없음)}"
BIN=""
# 1순위: 후보 이름과 정확히 맞는 파일 (여러 폴더면 가장 최근 것)
BEST_T=0
for d in "${DIRS[@]:-}"; do
  [ -d "$d" ] || continue
  for n in "${NAMES[@]:-}"; do
    [ -n "$n" ] || continue
    f="$d/$n"
    if [ -f "$f" ] && [ -x "$f" ]; then
      t="$(stat -c %Y "$f" 2>/dev/null || echo 0)"
      if [ "$t" -ge "$BEST_T" ]; then BEST_T="$t"; BIN="$f"; fi
    fi
  done
done
# 2순위: 이름이 대소문자만 다른 파일
if [ -z "$BIN" ]; then
  for d in "${DIRS[@]:-}"; do
    [ -d "$d" ] || continue
    for n in "${NAMES[@]:-}"; do
      [ -n "$n" ] || continue
      f="$(find "$d" -maxdepth 1 -type f -executable -iname "$n" 2>/dev/null | head -1 || true)"
      [ -n "${f:-}" ] && { BIN="$f"; break 2; }
    done
  done
fi
# 3순위: 후보 폴더 맨 위에서 가장 최근 실행 파일 (라이브러리·빌드 스크립트 제외)
if [ -z "$BIN" ]; then
  for d in "${DIRS[@]:-}"; do
    [ -d "$d" ] || continue
    f="$(find "$d" -maxdepth 1 -type f -executable \
        ! -name '*.so' ! -name '*.d' ! -name '*.rlib' ! -name '*.rmeta' \
        ! -name '*.a' ! -name 'build-script-*' ! -name '*.AppImage' \
        -printf '%T@ %p\n' 2>/dev/null | sort -nr | head -1 | cut -d' ' -f2- || true)"
    if [ -n "${f:-}" ] && [ -x "$f" ]; then
      t="$(stat -c %Y "$f" 2>/dev/null || echo 0)"
      if [ "$t" -ge "$BEST_T" ]; then BEST_T="$t"; BIN="$f"; fi
    fi
  done
fi

if [ -z "${BIN:-}" ] || [ ! -x "$BIN" ]; then
  echo "release 실행 파일을 못 찾았어요. 찾아본 폴더:" >&2
  for d in "${DIRS[@]:-}"; do
    if [ -d "$d" ]; then
      echo "  $d" >&2
      ls -la "$d" 2>/dev/null | head -30 | sed 's/^/    /' >&2 || true
    else
      echo "  $d (없음)" >&2
    fi
  done
  echo "먼저 cargo build --release 가 성공했는지, 위 폴더에 실행 파일이 있는지 확인해 주세요." >&2
  exit 1
fi
echo "실행 파일: $BIN"

if [ "$RUN" = "1" ]; then
  echo "실행: $BIN"
  # AppImage 환경변수가 남아 있으면 WebKit 경로가 꼬이고, GTK 입력기
  # 모듈(im-fcitx5.so)을 AppImage 마운트 안에서 찾다가 Gtk-WARNING이 난다.
  # 마운트(/tmp/.mount_* 또는 $APPDIR)를 가리키는 값만 걷어내고 실행한다.
  # GTK_IM_MODULE=fcitx 자체는 남겨 시스템 모듈로 정상 로드되게 한다.
  clean_path_list() {
    local value="${!1:-}" out="" entry
    [ -n "$value" ] || return 0
    local IFS=:
    for entry in $value; do
      case "$entry" in
        ""|*/.mount_*|"${APPDIR:-/nonexistent}"*) ;;
        *) out="${out:+$out:}$entry" ;;
      esac
    done
    if [ -n "$out" ]; then export "$1=$out"; else unset "$1"; fi
  }
  for v in LD_LIBRARY_PATH LD_PRELOAD PATH XDG_DATA_DIRS XDG_CONFIG_DIRS \
           GTK_PATH GIO_EXTRA_MODULES GST_PLUGIN_PATH GST_PLUGIN_SYSTEM_PATH \
           QT_PLUGIN_PATH QML2_IMPORT_PATH PYTHONPATH; do
    clean_path_list "$v"
  done
  for v in GTK_IM_MODULE_FILE GTK_EXE_PREFIX GTK_DATA_PREFIX GIO_MODULE_DIR \
           GSETTINGS_SCHEMA_DIR WEBKIT_EXEC_PATH PYTHONHOME PERLLIB \
           FONTCONFIG_PATH FONTCONFIG_FILE; do
    case "${!v:-}" in
      */.mount_*|"${APPDIR:-/nonexistent}"*) unset "$v" ;;
    esac
  done
  unset APPDIR APPIMAGE ARGV0 OWD
  exec "$BIN"
fi
