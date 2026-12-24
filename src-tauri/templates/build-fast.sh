#!/usr/bin/env bash
# 빠른 테스트 빌드 (프로젝트 폴더 안에 넣고 실행) — OMA-Zip 내장 템플릿
#
#   ./build-fast.sh            디버그 빌드, AppImage 없이 실행 파일만 (가장 빠름)
#   ./build-fast.sh release    릴리스 빌드, AppImage 없이 실행 파일만
#   ./build-fast.sh appimage   기존 build-appimage.sh 로 설치까지 (--install-deps 없음)
#   ./build-fast.sh --dry-run  실행할 명령만 출력
#
# 핵심:
# - 테스트할 때마다 AppImage(squashfs 압축)를 만들지 않습니다.
# - 같은 target 폴더를 재사용해 증분 빌드합니다. target 을 지우지 마세요.
# - mold 링커가 있으면 자동으로 씁니다 (링크 단계가 빨라집니다).
# - sccache 는 기본 꺼짐입니다. USE_SCCACHE=1 일 때만 켜고, 그때는
#   증분 빌드를 끕니다 (둘을 같이 쓰면 sccache 가 증분을 막습니다).
#   sccache 는 폴더를 새로 풀거나 프로젝트를 오갈 때 유리하고,
#   같은 폴더에서 조금씩 고칠 때는 증분 빌드가 보통 더 빠릅니다.
set -euo pipefail
cd "$(dirname "$0")"

MODE="debug"
DRY_RUN=0
for arg in "$@"; do
  case "$arg" in
    debug|release|appimage) MODE="$arg" ;;
    --dry-run) DRY_RUN=1 ;;
    -h|--help) sed -n '2,17p' "$0"; exit 0 ;;
    *) echo "모르는 옵션: $arg (debug / release / appimage / --dry-run)"; exit 1 ;;
  esac
done

if [ "$MODE" = "appimage" ]; then
  CMD=(./build-appimage.sh --install)
else
  # 링커: mold 가 있으면 사용
  if command -v mold >/dev/null 2>&1; then
    export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-fuse-ld=mold"
    echo "mold 링커 사용"
  else
    echo "mold 없음 — 기본 링커 사용 (설치하면 링크가 빨라집니다)"
  fi

  if [ "${USE_SCCACHE:-0}" = "1" ] && command -v sccache >/dev/null 2>&1; then
    export RUSTC_WRAPPER=sccache
    export CARGO_INCREMENTAL=0
    echo "sccache 사용 (증분 빌드 끔)"
  else
    export CARGO_INCREMENTAL=1
    echo "증분 빌드 사용"
  fi

  if [ "$MODE" = "debug" ]; then
    CMD=(cargo tauri build --debug --no-bundle)
  else
    CMD=(cargo tauri build --no-bundle)
  fi
fi

echo "실행: ${CMD[*]}"
if [ "$DRY_RUN" = "1" ]; then
  exit 0
fi

time "${CMD[@]}"

if [ "$MODE" != "appimage" ]; then
  TARGET_DIR="$(cargo metadata --manifest-path src-tauri/Cargo.toml \
    --format-version 1 --no-deps 2>/dev/null \
    | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])' \
    2>/dev/null || true)"
  if [ -n "${TARGET_DIR:-}" ]; then
    BIN="$(ls -t "$TARGET_DIR/$MODE"/* 2>/dev/null | grep -v '\.d$' | head -1)"
    [ -f "$BIN" ] && echo "실행 파일: $BIN"
  fi
fi
