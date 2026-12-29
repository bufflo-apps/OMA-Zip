# OMA-Zip v41 (0.41.0)

> v41 (0.41.0): Settings are split into tabs (General / Compress / Extract / Integration / Backup & update) so the dialog does not break on narrow windows. Split archives show a guide (part size, part count after compression, how to join by opening .001; missing parts are listed by name when opening or joining). Tools menu is grouped by topic (Check & info / View & search / Edit & convert / Split files / Extract & run / Settings, all items visible in two columns). Extract paths are now 10 in a single row (was 20 in two rows); existing settings keep the first 10. The deploy toolbar icon was removed and build presets (cargo build, build-appimage/build-fast/build-release) were removed from post-extract run presets; post-extract run itself and deploy settings remain, and custom commands still work. Do not build v40 or older.
>
> v40 (0.40.0): opening an archive now shows only the top-level folder first (double-click to enter; files at the root are shown too; [Full list] toggles the whole tree). Tar-family listing uses 1MiB buffers on both sides. Dolphin right-click menu: "폴더이름.tar.zst로 압축하기" / "폴더이름.zip으로 압축하기" (created file uses the real folder name) / "다음으로 압축하기..." (format dialog); CLI `--compress tar.zst <files>`, `--compress zip <files>`, `--compress-dialog <files>`; install/remove buttons in Settings. Note: .desktop service-menu labels are static text, so the menu cannot substitute the actual folder name into the label; the created archive name does use it. Do not build v39 or older.
>
> v38 (0.38.0): parallel extract temp-file race fixed (atomic counter + create_new). Do not build v37 or older.
> v37 (0.37.0): deep-test fixes — AES-256 zip can be listed/opened (password prompt for header-encrypted 7z), 7z/rar/ISO/CAB/ARJ/LZH open+extract with 7z/bsdtar fallback (bsdtar-only listing fixed, RAR5 via bsdtar when 7z fails, no password-prompt hang), zip extract O(n^2) fixed (many-file archives), Zip Slip via pre-existing symlinks blocked, archive-inside-input-folder no longer recurses, exclude patterns apply inside folders, duplicate names rejected clearly, split join/re-split guards, corrupt-zip repair resync + CRC check + data-descriptor support, checksum/content-search single pass, conflict policy keeps empty folders. Do not build v36 or older.
>
> v36 (0.36.0): update check (URL in Settings, check on start/manual, notify only — never forced), error log file (~/.local/state/bufflozip/error.log) with path-masked export on user consent (no auto-send), settings/bookmarks backup export/import (JSON, preview before restore, current settings kept as settings.json.bak), packaging: deb/rpm/AppImage via ./build-packages.sh and Flatpak manifest in packaging/flatpak/. Do not build v35 or older.
>

> v35 (0.35.0): common rules — parallel/virtual-scroll/cache, CSP + escaping + arg-injection guards, AES-256 zip & 7z create, RAR5/ISO/CAB/ARJ/LZH open (system 7z/bsdtar), conflict policy (overwrite/skip/rename/newer/trash), SHA-256/CRC manifest, preview, rename/comment, convert, split join/re-split, profiles, zip repair, recent/favorites/content search/duplicates, Zip Slip + bomb guard. Do not build v34 or older.
>
> v34 (0.34.0): tar.zst split/level/store options — split size 1-5GB (name.tar.zst.001, .002…, open .001 and the rest are found automatically), compression level 1/3/9, already-compressed files (zip/mp4/jpg…) stored without recompressing, default format setting (tar.zst). Dolphin right-click compress opens with saved settings; type a name and press Compress. Do not build v33 or older.
> v33 (0.33.0): compress/extract progress popup in the center of the window — current file, byte-based %, processed/total size, file count, speed, estimated time left, elapsed time, Cancel button. Cancelling a compress leaves no result file; cancelling an extract keeps files already extracted. Do not build v32 or older.
> v32 (0.32.0): Dolphin right-click service menus — "OMA-Zip으로 압축" on files/folders, "OMA-Zip으로 풀기/열기" on archives. Menus register to ~/.local/share/kio/servicemenus/ on launch with the current executable path (works for .deb, ~/.local and AppImage installs); the .deb also ships /usr/share/kio/servicemenus/. Compress opens the dialog only and never auto-runs. If menus do not appear, restart Dolphin. Do not build v31 or older.
>
> v31 (0.31.0): large-file fix — zip64 is now enabled for files near/over 4GB (previously compression aborted past 4GB), streaming copy with a bounded 256KiB buffer. tar.zst create/list/extract confirmed (already supported, level 3, multithreaded). Do not build v30 or older.
>
> v30 (0.30.0): renamed from BuffloZip to OMA-Zip (OMA- = public distribution, Bufflo = internal). No feature change.


## v29에서 좋아진 것 (공통 진행 상태창)
- 공통 진행 상태창: 작업명·현재 항목·진행율 %와 막대·처리/전체 개수·경과시간 표시, 완료 시 닫기 버튼 있는 완료 알림, 실패 시 오류 알림. 전체 개수를 모르면 가짜 % 없이 움직이는 막대로 표시.
- 여는 중·푸는 중·압축 중·추가·삭제·테스트·CLI 실행·드래그 직접
  풀기에 상태창이 뜹니다. 풀기/압축/추가/삭제/테스트는 실제 파일
  개수 기준 진행율이고, 개수를 모르는 작업은 움직이는 막대입니다.
- 화면·메뉴·기능은 v28 그대로입니다. 확인할 것: ① 하단 v0.29.0
  ② 풀기/압축 때 오른쪽 아래 상태창에 %·개수·경과시간이 뜨고
  끝나면 완료 알림+닫기 버튼이 남는지 ③ 실패하면 오류 알림이 뜨는지.
  v28 이하는 빌드하지 마세요.


## v28에서 좋아진 것 (v25 사이즈로 되돌리고 툴팁만 유지)
- Bufflo 지시(2026-12-20)대로 v27의 큰 공통 규격을 버리고 **v25
  아이콘·폰트 사이즈로 되돌렸습니다**: 본문 13px(v27 14.5px),
  도구모음 아이콘 20px(v27 29px)·버튼 여백 4px 12px(v27 최소
  64×58px), 메뉴바 여백 2px 6px(v27 최소 높이 48px), 왼쪽
  북마크 사이드바 168px(v27 216px), 파일 리스트 행 여백
  4px 10px(v27 9px 10px)·이름 굵기 원래대로, 체크박스 15px
  (v27 17px), 빈 화면 아이콘 56px(v27 72px), 하단 버전 10px.
- v27에서 넣은 **빠른 마우스오버 툴팁(약 0.3초, 영어/한국어
  연동)만 유지**했습니다. 검색칸은 v25처럼 도구모음 오른쪽으로
  돌아갔고, 풀기 버튼 강조색도 v25처럼 없앴습니다.
- **메뉴 앞에 프로그램 이름(🦬 OMA-Zip)을 넣지 않았습니다**
  (v27 로고 제거). v26 전용 아이콘(보라+주황 압축상자+ZIP 배지)
  파일은 그대로 유지합니다.
- 기능 변경 없음: 풀기 경로 20개, 북마크, 드래그앤드롭 풀기,
  경로별 실행 명령, 영어 기본/한국어 전환, 파일 연결 그대로.
- 확인할 것: ① 하단 v0.28.0, 메뉴 앞에 프로그램 이름이 없는지
  ② 아이콘·폰트가 v25 크기로 돌아오고 툴팁만 빠르게 뜨는지
  (영어/한국어 전환 포함) ③ 풀기 경로 20개·북마크·드래그
  풀기가 v25처럼 되는지 (옛 창을 모두 닫고 새 폴더에서 빌드)

## v27에서 좋아진 것 (공통 화면 규격 v1)
- **전 프로그램 공통 화면 규격의 기준 버전**입니다. 상단 바 왼쪽
  🦬 OMA-Zip 로고, 가운데 파일 이름 찾기 검색, 오른쪽 언어 + 🎨 테마.
  그 아래 큰 아이콘 도구모음(버튼 최소 54px·아이콘 29px·아래 이름표),
  주요 동작인 **풀기**만 강조색, 마우스오버하면 약 0.3초 뒤 툴팁이
  빠르게 뜨고 언어(영어/한국어)를 따라갑니다.
- 왼쪽 북마크 사이드바를 넓히고 행을 키웠고, 가운데 파일 리스트 행
  높이·이름 굵기·체크박스를 키웠습니다. 본문 글자 14.5px, 빈 화면
  큰 아이콘+안내, 하단 상태바와 오른쪽 아래 v0.27.0.
- 기능은 v26과 완전히 동일합니다: 풀기 경로 20개 버튼, 북마크 폴더,
  드래그앤드롭 풀기, 경로별 실행 명령, 영어 기본/한국어 전환,
  파일 연결, 설정·단축키 그대로입니다. 화면 파일과 버전 표기만 바꿨고,
  sw-register.json을 새로 넣었습니다.
- 확인할 것: ① 하단 v0.27.0 ② 도구모음 아이콘이 커지고 풀기만
  강조색인지, 마우스오버 툴팁이 빠르게 뜨는지 (영어/한국어 전환 포함)
  ③ 풀기 경로 20개·북마크·드래그 풀기가 v26처럼 되는지
  (옛 창을 모두 닫고 새 폴더에서 빌드하세요)


## v26에서 좋아진 것
- **전용 아이콘으로 교체**: 기존 아이콘(크림 배경+네이비 지퍼)은 다른
  Bufflo 프로그램들과 파일이 완전히 동일해서 앱 메뉴·작업표시줄·독에서
  구별이 안 됐다. 새 아이콘은 보라색 배경에 주황색 압축 상자, 상자 앞면
  지퍼(은색 이빨+청록 손잡이), 오른쪽 아래 청록 "ZIP" 배지라 한눈에
  OMA-Zip인 걸 알 수 있다. 32px 작은 크기에서도 보라+주황 색 덩어리로
  구별된다.
- 아이콘 크기 512x512 추가: 기존 32/128/256에 512를 더해
  src-tauri/icons/에 32·128·256·512와 1024 원본(icon-1024.png)을 넣었다.
  전부 RGBA PNG(투명 모서리)다. 다시 만들려면 프로젝트 루트에서
  `python3 tools/make-icon.py` (Pillow 필요).
- 반영 경로 전부 새 아이콘: tauri.conf.json bundle.icon(32/128/256/512,
  AppImage·deb 번들과 창 아이콘), install-appimage.sh가
  ~/.local/share/icons/hicolor/{32,128,256,512}x…/apps/bufflozip.png로
  복사하고 bufflozip.desktop의 Icon=은 512 절대경로를 가리킨다.
  파일 끌어내기 드래그 아이콘(lib.rs의 128x128.png)도 같은 파일이라
  자동으로 새 아이콘이 된다. 내장 install 템플릿도 512가 있으면 복사한다.
- 기능은 v25와 완전히 동일하다. 아이콘·버전 표기만 바꿨다.
- 확인할 것: ① 하단 v0.26.0 ② ./build-appimage.sh --install 후 앱 메뉴·
  독·작업표시줄에서 보라+주황 상자 아이콘으로 보이는지 (옛 아이콘이
  남아 있으면 로그아웃/재로그인 또는 아이콘 캐시 갱신 후 확인)
  ③ zip 파일 더블클릭으로 열리는지, 창 아이콘도 새것인지


## v25에서 좋아진 것
- BuffloTree v8와 같은 테마 6종(어두운 3: 다크그린·곤색·다크그레이 /
  차분한 3: 카페 카라멜·연한그레이·슬레이트 블루)을 상단 오른쪽
  한국어 옆 🎨 테마 선택에서 바로 바꿀 수 있다. 기본값은 기존
  카페 카라멜이고, 고른 테마는 설정(settings.json)과 함께 저장돼
  껐다 켜도 유지된다. 설정 창에서도 바꿀 수 있다. 공통 색상 파일은
  themes/bufflo-themes.css, 설명은 themes/THEMES.md.
- 실행 시 Gtk-WARNING fcitx 오류 수정: OMA-Zip AppImage 안에서
  실행한 자식 앱이 AppImage 마운트(/tmp/.mount_*)를 가리키는
  환경변수(GTK_IM_MODULE_FILE 등)를 물려받아 입력기 모듈
  im-fcitx5.so를 마운트 안에서 찾다가 경고를 냈다(앱이 죽는 오류는
  아니고, 자식 앱에서 한국어 입력이 안 될 수 있는 문제).
  이제 CLI 명령과 xdg-open 자식에게 마운트 경로만 걷어내서
  시스템 입력기 모듈을 쓰게 한다. build-release.sh 템플릿도 v3으로
  같은 정리를 하고, 풀기 경로에 남은 옛 v1/v2 템플릿은 자동으로
  새것으로 교체된다(직접 만든 파일은 건드리지 않음).
- 확인할 것: ① 하단 v0.25.0, 상단 오른쪽 한국어 옆 테마 선택
  ② 테마 6종을 바꿔보며 글자가 읽히는지, 껐다 켜도 유지되는지
  ③ cargo build --release && ./build-release.sh --run-only 프리셋으로
  실행했을 때 fcitx Gtk-WARNING이 안 나오는지, 실행된 앱에서
  한국어 입력이 되는지


## v24에서 좋아진 것
- 실행 명령 프리셋에 `cargo build --release`(AppImage 없이 빠른 테스트 빌드)와
  `cargo build --release && ./build-release.sh --run-only`(빌드 후 바로 실행)를
  추가했다. 풀기 경로 오른쪽 클릭 → 명령 선택에서 고르면 된다.
- `build-release.sh` 내장 템플릿 추가: 풀기 경로에 없으면 만들어 주고,
  이미 있으면 덮어쓰지 않는다. 공유 target 폴더도 cargo metadata로 찾아
  방금 만든 release 실행 파일을 실행한다. 단독으로도 쓸 수 있다:
  `./build-release.sh --run` (빌드+실행), `./build-release.sh` (빌드만).
- 확인할 것: ① 하단 v0.24.0 ② 프리셋에서 cargo build --release 선택해
  저장 후 풀면 AppImage 없이 빌드만 되는지 ③ 빌드 후 실행 프리셋으로
  앱 창이 바로 뜨는지

## v22에서 고친 것

## v22에서 고친 것
- 풀기 경로 설정에서 찾아보기로 폴더를 고르면 설정 창이 사라져 등록이
  안 되던 오류 수정. 폴더 선택 창이 설정 창 위에 겹쳐 뜨고, 고른
  경로·이름·실행 명령이 그대로 남아 저장된다.
- 폴더 선택 창의 새 폴더 만들기를 입력칸 방식으로 바꿨다(prompt가
  WebKit에서 막힐 수 있었음). 만들면 그 폴더 안으로 바로 들어가
  그대로 선택하면 신규 폴더가 지정된다.
- 아직 없는 새 폴더 경로를 직접 입력해 저장하면 폴더를 만들어 등록한다.
  경로가 비었거나 저장에 실패하면 창을 닫지 않고 이유를 보여준다.
- 확인할 것: ① 하단 v0.22.0 ② 빈 풀기 경로 클릭 → 찾아보기 →
  새 폴더 만들기 → 선택 → 저장하면 버튼에 등록되는지
  ③ 없는 경로를 직접 입력해 저장하면 폴더가 생기고 등록되는지


## v21에서 고친 것
- 실행 명령 프리셋에 `./build-appimage.sh && ./install-appimage.sh`와
  `./install-appimage.sh`를 추가했다. build가 끝나면 install까지 한 번에 된다.
- install-appimage.sh 내장 템플릿 추가: 풀기 경로에 스크립트가 없으면
  제품 이름(tauri.conf.json productName)에 맞춰 만들어 주고, 이미 있으면
  덮어쓰지 않는다. 이어 붙인 명령의 스크립트 두 개 모두 만든다.
- 다른 앱을 빌드해 실행 중이어도 다른 앱을 또 실행할 수 있다.
  CLI 명령을 동시에 여러 개 실행할 수 있게 바꿨고(출력에 [#번호] 표시),
  실행 중인 명령이 있는 창은 새 zip을 열어도 닫지 않는다.
  중지 버튼은 실행 중인 명령을 전부 멈춘다.
- 확인할 것: ① 하단 v0.21.0 ② 풀기 경로 오른쪽 클릭 실행 명령 목록에
  build && install 프리셋이 보이는지 ③ 한 앱을 cargo run으로 실행한
  상태에서 다른 앱도 실행되는지

## v20에서 고친 것
- 압축 풀고 바로 실행하는 명령 프리셋에
  `env -u LD_LIBRARY_PATH -u WEBKIT_EXEC_PATH cargo run`을 추가했다.
  풀기 경로 오른쪽 클릭 설정에서 선택해 저장하면, 그 경로로 풀기가
  끝난 뒤 이 명령까지 한 번에 실행된다.
- 이 명령도 `cargo run`과 마찬가지로 Cargo.toml이 있는 안쪽
  폴더(src-tauri 우선)에서 실행된다.
- 기존 프리셋(deploy.sh, cargo run, build-appimage.sh 등)과
  기본 언어 영어·Settings 한국어 전환은 그대로다.
- 확인할 것: ① 옛 창 모두 닫고 새 폴더에서 빌드, 하단 v0.20.0
  ② 풀기 경로 오른쪽 클릭 → 실행 명령 목록에 env 프리셋이 보이는지
  ③ 그 프리셋으로 저장하고 풀면 CLI 첫 줄에 안쪽 폴더가 찍히며 실행되는지

## v19에서 고친 것

## v19에서 고친 것
- 프로그램 기본 언어를 영어로 바꿨다. 도구 메뉴나 도구모음의
  Settings(설정)에서 한국어로 바꿀 수 있고, 선택한 언어는
  설정 파일에 저장돼 다음 실행에도 유지된다.
- 메뉴·버튼·설정 창·상태 문구가 영어/한국어로 전환된다.
  기존 풀기 경로 20개와 내장 스크립트 템플릿은 그대로다.
- 확인할 것: ① 옛 창 모두 닫고 새 폴더에서 빌드, 하단 v0.19.0
  ② 처음 실행하면 영어로 보이는지
  ③ Settings에서 한국어로 바꾸고 다시 실행해도 한국어로 남는지

## v18에서 고친 것
- 풀기 경로 개수를 10개에서 20개로 늘렸다. 버튼은 2줄(10개씩)로
  표시하고, 단축키 Ctrl+1~0은 처음 10개만 유지하며 11~20번은
  클릭으로 쓴다. 기존에 저장한 10개 경로는 그대로 유지되고
  뒤에 빈 경로 10개가 추가된다.
- 확인할 것: ① 옛 창 모두 닫고 새 폴더에서 빌드, 하단 v0.18.0
  ② 풀기 경로 버튼이 2줄 20개로 보이고 기존 경로가 남아 있는지
  ③ 11~20번 버튼에 경로를 저장해 클릭으로 풀리는지

## v16에서 고친 것
- 풀기 경로 버튼 10개를 2줄(5개씩)로 표시한다.
- cargo run 같은 cargo 명령은 풀기 경로에 Cargo.toml이 없으면
  그 안쪽 폴더에서 Cargo.toml을 찾아 그 안에서 실행한다
  (src-tauri 우선, target·node_modules 제외).
- 새 창이 뜰 때 기존 OMA-Zip 창을 닫아 창이 쌓이지 않는다.
- 확인할 것: ① 옛 창 모두 닫고 새 폴더에서 빌드, 하단 v0.17.0
  ② 풀기 경로가 2줄로 보이는지 ③ cargo run 명령이 안쪽 폴더에서
  실행되는지(CLI 첫 줄 폴더 표시) ④ zip을 새로 열면 기존 창이
  닫히고 새 창만 남는지

## v15에서 고친 것
- 창 맨 앞: v14는 항상-위를 1.2초 만에 무조건 풀어서, KWin 포커스
  가로채기 방지로 포커스를 못 받은 새 창이 다시 뒤로 가라앉았다.
  이제 포커스를 실제로 받을 때까지 항상-위를 유지하고 그 사이
  show/focus를 반복 요청한다. 클릭해 포커스가 오면 항상-위를 푼다.
  새 창과 첫 창 모두 처음부터 항상-위로 뜬다.
- 풀기 경로별 실행 명령: 풀기 경로 버튼 오른쪽 클릭 → 경로를 직접
  입력(또는 찾아보기)하고, 풀기 후 실행할 명령을 deploy.sh /
  cargo run / build-appimage.sh / build-fast.sh 중에서 선택하거나
  직접 입력해 한 번에 저장한다. 그 경로로 풀기가 끝나면 명령을
  푼 폴더에서 하단 CLI 창으로 바로 실행한다(업로드/배포까지 한 번에).
  풀기 경로 10개 설정 창에서도 명령을 적을 수 있고, 명령이 있는
  버튼에는 🚀가 붙는다. 전역 deploy 자동 실행 설정에도 프리셋 선택 추가.
- 확인할 것: ① 옛 OMA-Zip 창을 모두 닫고 새 폴더에서 빌드,
  하단 v0.15.0 ② zip 더블클릭 시 새 창이 맨 앞에 뜨고 뒤로
  숨지 않는지, 클릭하면 항상-위가 풀리는지 ③ 풀기 경로 오른쪽
  클릭에서 경로+명령 저장 후 그 버튼으로 풀면 명령까지 실행되는지

리눅스(Ubuntu·Arch)용 압축/해제 프로그램. Rust + Tauri 2. 화면은 Ark 방식
(메뉴바 · 도구모음 · 파일 목록 · 상태바).

## 기능 3가지

1. **선택해서 드래그앤드롭으로 바로 풀기**
   - 압축 파일(zip 등)을 창에 끌어다 놓거나 열기로 엽니다.
   - 파일을 선택(Ctrl/Shift 클릭)해서 **풀기 경로 버튼**이나 북마크에 끌어다 놓으면
     중복 여부를 묻지 않고 덮어쓰며 바로 풉니다.
   - 창 밖 Dolphin·바탕화면으로 끌어내면 그 폴더에 바로 풉니다.
     중복 파일이 있어도 묻지 않고 덮어씁니다.
2. **풀기 경로 20개 저장**
   - 상단 풀기 경로 버튼 20개(2줄). 클릭하거나 처음 10개는 **Ctrl+1 ~ Ctrl+0** 누르면 선택한 파일
     (선택이 없으면 전체)을 그 폴더에 묻지 않고 덮어쓰며 풉니다.
   - 버튼 오른쪽 클릭으로 이름/경로 설정. 도구 > 풀기 경로 설정에서 한 번에 수정.
3. **북마크에 압축 저장**
   - 왼쪽 북마크 클릭 → 그 폴더에 압축 저장 창.
   - 파일을 북마크에 끌어다 놓으면 바로 zip으로 압축해서 그 폴더에 저장합니다.
   - 북마크 오른쪽 클릭으로 수정/삭제, ＋ 버튼으로 추가.

그 밖에: 파일 추가/삭제(zip·tar 계열), 압축 테스트, 폴더 탐색, 이름 찾기,
정렬, 더블클릭으로 파일 열기.

## v14에서 고친 것

- **zip을 열 때마다 별도 새 창이 맨 앞에 뜹니다.** 기존 창을
  끌어올리는 방식은 Ubuntu KDE X11에서도 KWin 포커스 가로채기
  방지 때문에 뒤로 숨는 일이 반복됐습니다 (소켓 스레드에서 창
  표시/포커스를 호출했고, 항상-위를 0.4초 만에 풀어 활성화 전에
  다시 뒤로 갈 수 있었습니다). 이제 같은 프로세스 안에서 새
  창을 만들어 그 창에 압축을 열고, 표시 직후 항상-위를 1.2초
  걸었다 풀어 맨 앞을 보장합니다. 기존 창에서 보던 압축은
  그대로 남고, 창 하나를 닫아도 다른 창은 계속 살아 있습니다.
  마지막 창을 닫으면 종료합니다. 파일 없이 아이콘으로 다시
  실행해도 새 창이 뜹니다.
- 창마다 상태가 독립적입니다. 드래그 꺼내기 핸들러와 드래그/CLI
  이벤트를 창별로 분리했고, 설정 파일은 잠금+임시 파일 rename으로
  동시 저장에도 깨지지 않습니다.
- 확인할 것: ① 하단 버전 v0.14.0 (옛 창이 떠 있으면 단일
  인스턴스로 옛 버전이 새 창을 띄우니, 먼저 OMA-Zip 창을 모두
  닫고 실행) ② OMA-Zip을 켜 둔 채 다른 창 뒤에 두고 zip을
  더블클릭하면 새 창이 맨 앞에 뜨는지, 기존 창 압축이 그대로인지
  ③ 새 창에서 드래그로 꺼내기와 CLI 패널이 되는지, 창 하나를
  닫아도 다른 창이 살아 있는지.

## v13에서 고친 것

- **zip 파일을 열면 실행 중인 창이 맨 위로 올라옵니다.** 이미
  OMA-Zip이 떠 있는 상태에서 zip을 더블클릭하면 그 창에서
  열리면서 창을 앞으로 가져옵니다. KDE/Wayland가 포커스
  가로채기를 막아 안 올라오던 경우를 위해 잠깐만 항상-위로
  올렸다가(0.4초) 풀고 다시 포커스를 줍니다. 처음 실행할 때도
  창이 뒤에 뜨지 않게 앞으로 가져옵니다.
- **폴더 아래에 파일이 펼쳐져 나옵니다.** 파일 리스트가 트리
  방식이 됐습니다.

  ```
  📁 bufflozip (21개)
     📁 src (3개)
        📄 app.js
        📄 index.html
        📄 style.css
     📄 README.md
  ```

  폴더 앞 ▼를 누르면 접히고 ▶를 누르면 다시 펼쳐집니다.
  폴더를 더블클릭해 그 안으로 들어가는 것, 체크박스·Ctrl/Shift
  선택, 드래그해서 풀기, 정렬은 그대로 됩니다. 검색 중에는
  전체 경로로 납작하게 보여줍니다.
- 확인할 것: ① 하단 버전 v0.13.0 (옛 창이 떠 있으면 단일
  인스턴스로 옛 버전 창이 그대로 열리니, 먼저 OMA-Zip 창을
  모두 닫고 실행) ② OMA-Zip을 켜 둔 채 다른 창 뒤에 두고
  zip을 더블클릭하면 창이 맨 위로 올라오는지 ③ 폴더 아래에
  파일이 들여쓰기로 펼쳐져 나오는지, ▼로 접히는지.

## v12에서 고친 것

- **압축파일을 열면 바로 파일 리스트가 나옵니다.** 예전에는
  `bufflozip/`처럼 최상위 폴더 하나만 있는 압축을 열면 그 폴더
  한 줄만 나와서 클릭해야 리스트로 들어갔습니다. 이제 한 단계에
  폴더 하나만 있고 파일이 없으면 그 안으로 바로 들어갑니다
  (중첩된 단일 폴더도 파일이 갈라지는 단계까지 들어갑니다).
- 루트에 파일이 섞였거나 폴더가 여럿이면 예전처럼 그 단계부터
  보여줍니다. 빈 폴더만 있는 압축은 들어가지 않습니다.
- 브레드크럼(📦 압축 이름 › 폴더)과 마우스 뒤로 버튼으로 위
  단계로 올라가는 것은 그대로 됩니다. 상태바에 어느 폴더 안을
  보여주는지 나옵니다.
- 확인할 것: ① 하단 버전 v0.12.0 (옛 창이 떠 있으면 단일
  인스턴스로 옛 버전 창이 그대로 열리니, 먼저 OMA-Zip 창을
  모두 닫고 실행) ② 단일 폴더 zip을 열면 클릭 없이 파일
  리스트가 바로 나오는지 ③ 브레드크럼/뒤로 버튼으로 위로
  올라가는지.

## v11에서 고친 것

- **v10에서도 Dolphin 중복 팝업이 2번 뜨던 문제**: 상태바가
  "파일관리자에 놓았어요"였다는 건 직접 추출이 아니라 복사 방식으로
  떨어졌다는 뜻입니다. 그런데 v10은 복사 방식으로 떨어져도 그 사실을
  알 수 없었습니다 — DndExtract 등록 실패 경고가 곧바로 "드래그
  시작됨" 문구에 덮였고, KDE 판정 실패는 아예 표시가 없었습니다.
- 이제 드래그를 시작하면 상태바에 모드가 바로 뜹니다.
  - `드래그 시작됨 (직접 추출)` → Dolphin에 놓으면 묻지 않고 바로 풀림
  - `드래그 시작됨 (복사 방식: 이유)` → 중복 팝업이 뜰 수 있음.
    이유 문구를 그대로 알려주면 그 지점을 바로 고칠 수 있습니다.
- KDE 판정을 넓혔습니다: `XDG_CURRENT_DESKTOP`가 비어도
  `KDE_SESSION_VERSION`/`KDE_SESSION_UID`가 있으면 KDE로 봅니다.
- DndExtract 타깃에 다른 앱 전용 플래그를 명시했고, 데이터 요청에
  응대할 때 info 번호만이 아니라 MIME 이름으로도 맞춥니다.
- 직접 추출로 놓은 뒤에는 "놓았어요 — 바로 푸는 중…"이 뜨고,
  완료되면 "바로 풀었어요 ✔ 대상폴더"로 바뀝니다. 완료 문구를
  드래그 종료 문구가 덮지 않습니다.
- 확인할 것: ① 하단 버전 v0.11.0 (옛 창이 떠 있으면 단일 인스턴스로
  옛 버전 창이 그대로 열리니, 먼저 OMA-Zip 창을 모두 닫고 실행)
  ② 끌기 시작할 때 상태바가 "(직접 추출)"인지
  ③ Dolphin에 놓았을 때 팝업 없이 "바로 풀었어요 ✔"가 뜨는지.
  "(복사 방식: …)"가 뜨면 그 이유 문구를 그대로 보내주세요.

## v10에서 고친 것

- **Dolphin 중복 팝업이 v9에서도 뜨던 문제**: v9는 DndExtract와
  text/uri-list를 둘 다 제공했는데, Dolphin이 uri-list 복사를 먼저
  골라 중복 덮어쓰기 팝업이 그대로 떴습니다. 이제 **KDE 세션에서는
  uri-list를 아예 제공하지 않고 DndExtract만 남깁니다** (Wayland/X11
  공통). Dolphin이 복사 경로를 고를 수 없으므로 대상 폴더를 받아
  OMA-Zip이 직접 풀어 묻지 않고 덮어씁니다.
- KDE 판정은 `XDG_CURRENT_DESKTOP=KDE`, `KDE_FULL_SESSION`,
  세션 이름의 plasma/kde로 합니다. KDE가 아닌 환경(GNOME 등)에서는
  기존 uri-list 복사 fallback을 그대로 유지합니다.
- DndExtract 등록 자체가 실패하면 복사 fallback으로 끌리되, 상태바에
  그 사실을 알립니다 (그 경우 중복 팝업이 뜰 수 있습니다).
- uri-list를 빼면 창 안 슬롯/북마크 드롭도 끊기므로, 같은 앱·같은
  위젯 전용 내부 타입으로 창 안 드롭만 살렸습니다. 다른 앱은 이
  타입을 모르므로 복사 경로로 고를 수 없습니다.
- 확인할 것: ① Dolphin에 놓았을 때 중복 팝업 없이 바로 풀리는지
  ② 창 안 슬롯/북마크에 끌어다 놓으면 바로 풀리는지
  ③ 상태바에 "바로 풀었어요 ✔"가 뜨는지. 하단 버전 v0.10.0 확인.

## v9에서 고친 것

- **Dolphin 중복 덮어쓰기 팝업 제거**: v8까지는 임시 폴더에 푼 파일을
  Dolphin이 복사하는 방식이라, 같은 파일이 있으면 Dolphin이 폴더 합치기/
  덮어쓰기를 두 번 물었습니다. Dolphin 팝업 자체는 끌 수 없어서 방식을
  바꿨습니다. 이제 Ark와 같은 KDE DndExtract 방식으로, Dolphin·Plasma
  바탕화면에 놓으면 대상 폴더를 받아 OMA-Zip이 원본 압축에서 그 폴더로
  직접 풀어 묻지 않고 덮어씁니다. 상태바에 "바로 풀었어요 ✔ 대상폴더"가
  뜹니다.
- KDE가 아닌 파일관리자는 기존처럼 임시 파일 복사로 받습니다 (그쪽 중복
  처리는 그 파일관리자 규칙을 따릅니다).
- 창 안 경로 버튼/북마크에 놓는 바로 풀기, 풀기 경로 버튼/Ctrl+숫자는
  기존 그대로입니다.

## v8에서 고친 것

- **창 밖 드래그 신뢰성**: v7은 8px 넘게 움직인 뒤에야 준비+예약을 해서,
  빠르게 끌면 창을 벗어난 뒤에야 예약돼 드래그 시작 기회를 놓칠 수
  있었습니다. 이제 작은 파일은 누르는 순간 미리 풀고 예약까지 걸어 두고,
  Rust가 누른 지점에서 8px 넘게 움직였을 때만 실제로 시작합니다.
  클릭만 하고 놓으면 예약이 취소됩니다. 큰 파일은 끌기 시작할 때
  준비+예약하는 기존 방식 그대로입니다.
- 예약이 버튼 안 눌린 움직임이나 임계거리 이내 움직임에서 조용히
  사라지지 않습니다. 버튼을 놓친 예약은 15초 뒤 만료됩니다.
- COPY만 제공하던 것을 COPY|MOVE 둘 다 제공합니다 (Wayland에서는
  받는 쪽이 고릅니다). MOVE로 임시 파일이 옮겨가면 캐시를 비웁니다.
- 드롭 뒤에 받는 쪽이 데이터를 요청해도 응대할 수 있게, 데이터 핸들러를
  영구 설치로 바꿨습니다.
- 네이티브 드래그가 실제로 시작되면 상태바에 "드래그 시작됨"이 뜨고,
  시작에 실패하면 실패가 상태바에 그대로 나옵니다.

## v7에서 고친 것

- **중복 폴더 방지**: 압축 안에 최상위 폴더가 하나뿐이면 단축키/버튼으로 풀 때
  그 폴더를 또 만들지 않고 내용만 풉니다 (예: `bufflozip.zip` 안이
  `bufflozip/...` 뿐이면 풀기 경로 안에 `bufflozip/`가 또 생기지 않음).
  하위 폴더/파일을 선택해 풀면 공통 부모 폴더를 벗기고 풉니다.
  루트 파일이 섞인 압축은 원래 구조 그대로 풉니다.
- **드래그 중복 팝업 줄이기**: 루트 폴더를 끌어내면 폴더째가 아니라 내용물을
  직접 전달하고, 같은 항목/부모-자식이 겹쳐 전달되지 않게 했습니다.
  단, 대상 폴더에 같은 파일이 이미 있으면 복사 확인 팝업은 Dolphin이 띄우는
  것이라 OMA-Zip이 끌 수 없습니다. 묻지 않고 덮어쓰려면 풀기 경로
  버튼/Ctrl+숫자를 쓰세요.
- **마우스로 전부 선택**: 빈 곳에서 끌면 범위 선택, 체크박스 열을
  쓸어내리거나 Ctrl/Shift를 누른 채 행을 쓸어내려도 선택됩니다.
  머리글 체크박스는 일부만 선택된 상태에서도 누르면 전체 선택됩니다.
- **폴더 중복 표시**: `bufflozip (21개)`와 `bufflozip/`가 둘 다 보이던 것을
  하나로 합쳤습니다.

## v6에서 고친 것

- **탐색기·바탕화면으로 드래그해도 안 되던 문제**: 진짜 원인은 Wayland였습니다.
  Tauri 명령(이벤트 밖)에서 GTK 드래그를 시작하면 마우스 그랩 시리얼이 없어
  KDE 컴포지터가 요청을 버립니다. 이제 끌기 시작하면 드래그를 예약해 두고,
  버튼이 눌린 채 다음 마우스 움직임이 올 때 GTK 이벤트 안에서 실제로
  시작합니다. 작은 파일은 누르는 즉시 미리 풀어 두고, 같은 선택은 캐시를
  재사용해서 빠르게 끌어도 놓치지 않습니다. 창 안 경로 버튼/북마크에
  다시 놓으면 바로 풀기로 처리하는 것은 그대로입니다.

## v5에서 고친 것

- **하나씩 선택 안 되던 문제**: mousedown에서 파일 목록을 다시 그려 클릭한 행이
  사라지는 바람에 Ctrl+클릭으로 하나씩 쌓는 선택과 Shift 범위 선택이 끊겼습니다.
  이제 선택은 파일관리자 방식으로 mousedown에서 처리하고 화면만 맞춥니다.
  체크박스 토글, 여러 개 선택한 채 드래그, 끌지 않고 놓으면 하나만 선택도 됩니다.
- **Ctrl+A 안 되던 문제**: 체크박스나 검색창에 포커스가 있으면 단축키를 막고
  있었습니다. 이제 글자 입력 칸에서만 양보하고, 파일 목록을 클릭하면 목록에
  포커스가 가서 Ctrl+A 전체 선택이 됩니다.
- **Dolphin으로 드래그해도 안 풀리던 문제**: 창 밖으로 나간 뒤에야 추출과
  드래그 시작을 해서 파일관리자가 받지 못했고, 시작 실패도 조용히 삼켰습니다.
  이제 끌기 시작하면 선택 파일을 미리 임시 폴더에 풀어 두고, 창 가장자리에서
  바로 네이티브 드래그를 시작합니다. 실패하면 상태바에 오류가 그대로 나옵니다.
  창 안 경로 버튼/북마크에 다시 놓으면 바로 풀기로 처리합니다.

## v3에서 추가한 것

- **파일 여러 개 / 전체 선택**: 파일마다 체크박스, 머리글 체크박스로 전체 선택/해제,
  도구모음 전체선택·해제 버튼, **Ctrl+A** 전체 선택, Esc 해제, 편집 메뉴 선택 반전.
  Ctrl+클릭, Shift+클릭 범위 선택도 그대로 됩니다.
- **풀기 후 deploy.sh 자동 실행**: 도구 > deploy.sh 자동 실행 설정에서 켜면,
  압축 풀기가 문제없이 끝난 뒤 설정한 명령(기본 `./deploy.sh`)을 하단 CLI 창에서
  바로 실행합니다. 작업 폴더를 비우면 압축 푼 폴더에서 실행합니다.
  도구모음 🚀 deploy 버튼으로 지금 바로 실행도 됩니다.
- **하단 float CLI 창**: 아래에 떠 있는 패널(Ctrl+`)에서 명령을 직접 입력해 실행하고
  출력을 실시간으로 봅니다. 접기/닫기/지우기/중지, 제목줄 드래그로 높이 조절.

## v2에서 고친 것

- **파일 연결 제대로**: 설치하면 zip/tar/tar.gz/tar.bz2/tar.xz/tar.zst/7z/rar 등
  압축 파일 기본 앱이 OMA-Zip으로 등록돼 더블클릭으로 열립니다
  (`xdg-mime default`). 이미 떠 있으면 새 창을 또 열지 않고 그 창에서 열립니다.
  기본 앱을 바꾸고 싶지 않으면 `./build-appimage.sh --install-deps --install --no-default`.
- **AppImage 빌드/설치**: Ubuntu(apt)·Arch(pacman) 패키지 자동 설치, 구버전 Ubuntu
  libfuse2 폴백, 공유 cargo target에서도 OMA-Zip 결과물만 골라 설치.
  제거(`--uninstall`)하면 기본 앱 등록도 같이 지웁니다.
- **멀티코어 압축/풀기**: zip은 파일마다 병렬 압축/풀기, tar.gz/tar.bz2는 조각으로
  나눠 병렬 압축(표준 gzip/bzip2 멤버 연결이라 다른 도구로도 풀림),
  tar.xz/tar.zst는 인코더 멀티스레드. tar 풀기는 형식이 한 줄 흐름이라 순차입니다.
- **마우스 뒤로/앞으로 버튼**: 폴더 이동 기록을 오갑니다. Alt+←/→, Backspace도 뒤로.
  파일 선택 창에서는 뒤로 버튼이 위 폴더로 갑니다.

## 지원 형식

- 열기/풀기: zip, jar, tar, tar.gz(tgz), tar.bz2(tbz2), tar.xz(txz), tar.zst(tzst),
  gz, bz2, xz, zst 단일 파일. 7z/rar는 시스템에 `7z`(p7zip)나 `bsdtar`가 있으면
  목록/풀기만 됩니다.
- 만들기: zip, tar, tar.gz, tar.bz2, tar.xz, tar.zst
- 추가/삭제: zip, tar 계열 (다시 포장 방식이라 큰 압축은 시간이 걸립니다)

설정은 `~/.config/bufflozip/settings.json` 에 저장됩니다.

## 빌드 / 설치 (AppImage)

```bash
./build-appimage.sh --install-deps --install
```

- Ubuntu는 apt, Arch는 pacman으로 필요한 패키지를 설치합니다.
- 설치 위치 `~/.local/opt/bufflozip/OMA-Zip.AppImage`, 실행 명령 `bufflozip`,
  앱 메뉴 등록 + 압축 파일 기본 앱 등록 포함.
- 제거: `./install-appimage.sh --uninstall` (설정은 안 지움)
- Rust가 없으면 https://rustup.rs 에서 먼저 설치하세요.

## 구조

- `crates/zipcore` — 압축/해제 핵심 로직 (테스트 포함: `cargo test`)
- `src-tauri` — Tauri 백엔드 (설정, 명령, 드래그 꺼내기)
- `src` — 화면 (Ark 방식)

## v17
- build-appimage.sh·build-fast.sh·deploy.sh를 내장 템플릿으로 포함. 실행 명령이 이 스크립트를 가리키는데 풀기 경로에 파일이 없으면 만들어 주고, 이미 있으면 덮어쓰지 않음.
- 실행 명령 선택에 `./build-appimage.sh --install-deps --install` 추가.
