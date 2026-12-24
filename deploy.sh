#!/usr/bin/env bash
# 배포 스크립트 — OMA-Zip 내장 템플릿
# 기본 동작: build-appimage.sh가 있으면 AppImage를 만들어 설치하고,
# 없으면 cargo 릴리스 빌드만 합니다.
# 서버로 복사하는 배포가 필요하면 아래 DEPLOY_CMD를 채우세요.
#   예: DEPLOY_CMD="scp -P 8022 \$OUT user@host:~/app/"
set -euo pipefail
cd "$(dirname "$0")"

DEPLOY_CMD="${DEPLOY_CMD:-}"

if [ -x ./build-appimage.sh ]; then
  ./build-appimage.sh --install
elif [ -f src-tauri/Cargo.toml ] || [ -f Cargo.toml ]; then
  cargo build --release
else
  echo "배포할 프로젝트를 찾지 못했습니다. deploy.sh를 프로젝트에 맞게 고쳐주세요." >&2
  exit 1
fi

if [ -n "$DEPLOY_CMD" ]; then
  echo "배포 명령 실행: $DEPLOY_CMD"
  bash -lc "$DEPLOY_CMD"
fi
echo "배포 완료"
