# Bufflo 공통 테마 6종 (v2, 2026-12-19 확정 — 다크레드→다크그레이, 세이지→연한그레이)

모든 Bufflo 앱에 일관되게 적용하는 색상입니다. 어두운 3개 + 차분한 3개.
버튼·레이아웃은 앱마다 유사하게, 아이콘은 OMA-Zip 스타일
(크림 배경 `#f3ecdc`, 곤색 테두리 `#1b2a47`, 금색 강조 `#d4a441`, 둥근 사각형).

## 어두운 3개 (다크그린·곤색은 BuffloMP3 색상, 다크그레이는 v8 교체)
| 테마 | id | 배경 --bg | 패널 --panel | 글자 --text | 강조 --accent | 보조강조 --accent2 | 선택 --sel |
|---|---|---|---|---|---|---|---|
| 다크그린 | `dark-green` | #050807 | #0c1210 | #e6f2ea | #159947 | #35d07f | #173d28 |
| 곤색 | `navy` | #070b14 | #0d1526 | #e8eefc | #2f5fd0 | #8fb0ec | #1b2a47 |
| 다크그레이 | `dark-gray` | #111214 | #1a1c1f | #eceff3 | #8a94a6 | #c2cad6 | #2c313a |

## 차분한 3개
| 테마 | id | 배경 --bg | 패널 --panel | 글자 --text | 강조 --accent | 보조강조 --accent2 | 선택 --sel |
|---|---|---|---|---|---|---|---|
| 카페 카라멜 (기존) | `caramel` | #f3e6d3 | #fffaf0 | #43301f | #b7793c | #8a5a24 | #f0dcba |
| 연한그레이 | `light-gray` | #e8e9eb | #f7f7f8 | #2b2e33 | #6b7280 | #4b5563 | #dde1e6 |
| 슬레이트 블루 | `slate` | #e4e9ef | #f7f9fc | #26313f | #4a6a8a | #36536f | #d7e2ee |

전체 변수(--panel2 --side --line --line-soft --muted --on-accent --hover
--input --danger --pending 등)는 같은 폴더 `bufflo-themes.css`에 있습니다.

## 다른 앱에 적용하는 법
1. `bufflo-themes.css` 내용을 앱 style.css 맨 위에 붙입니다.
2. 색상을 직접 쓰지 말고 `var(--bg)`, `var(--panel)`, `var(--text)`,
   `var(--accent)`처럼 변수로 씁니다.
3. 상단 오른쪽 언어 선택 옆에 🎨 테마 선택을 두고, 고르면
   `document.documentElement.dataset.theme = 이름`으로 바꾸고
   localStorage에 저장해 재시작해도 유지합니다. 기본값은 `caramel`.

## 도구줄 버튼 (OMA-Zip 방식)
재스캔부터 TreeMap까지 도구줄 버튼은 OMA-Zip처럼 아이콘(이미지)이 위,
이름이 아래에 오는 세로 버튼으로 통일합니다. 배경은 투명, 마우스를 올리면
패널색 배경 + 테두리, 선택된 보기 버튼만 강조색으로 채웁니다.
