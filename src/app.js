'use strict';
/* ===== Common progress status window (2026-12-23, all Bufflo/OMA apps) =====
   Fixed cute panel: job name, current item, % + bar, done/total count,
   elapsed time. Completion stays with a Close button (auto-hides after 8s);
   errors stay until closed. Unknown total = animated indeterminate bar,
   never a fake %. Background jobs (folder-size calc, auto index refresh)
   never overwrite a foreground job or a completion/error notice. */
const OMAProgress = (() => {
  let box = null, cur = null, bg = null, tick = null, autoHide = null;
  const ko = () => (document.documentElement.lang || "").startsWith("ko");
  const L = () => ko()
    ? { done: "완료 ✔", error: "오류", close: "닫기", elapsed: "경과", working: "작업 중…",
        cancel: "취소", cancelling: "취소 중…", eta: "남은 시간 약", speed: "속도", files: "파일" }
    : { done: "Done ✔", error: "Error", close: "Close", elapsed: "elapsed", working: "Working…",
        cancel: "Cancel", cancelling: "Cancelling…", eta: "about", speed: "speed", files: "files" };
  function ensure() {
    if (box) return box;
    box = document.createElement("div");
    box.className = "oma-prog"; box.hidden = true;
    box.setAttribute("role", "status"); box.setAttribute("aria-live", "polite");
    box.innerHTML = '<div class="oma-prog-head"><span class="oma-prog-title"></span>' +
      '<button type="button" class="oma-prog-close"></button></div>' +
      '<div class="oma-prog-current"></div>' +
      '<div class="oma-prog-bar"><div class="oma-prog-fill"></div></div>' +
      '<div class="oma-prog-meta"></div>' +
      '<div class="oma-prog-actions"><button type="button" class="oma-prog-cancel"></button></div>';
    box.querySelector(".oma-prog-close").onclick = () => dismiss();
    box.querySelector(".oma-prog-cancel").onclick = () => {
      if (cur && cur.onCancel && !cur.cancelling) {
        cur.cancelling = true; render();
        try { cur.onCancel(); } catch (e) { /* 취소 요청 실패는 작업 오류로 표시됨 */ }
      }
    };
    document.body.appendChild(box);
    return box;
  }
  const fmtElapsed = (ms) => {
    const s = Math.max(0, Math.round(ms / 1000));
    if (s < 60) return s + "s";
    if (s < 3600) return Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0");
    return Math.floor(s / 3600) + ":" + String(Math.floor(s % 3600 / 60)).padStart(2, "0") +
      ":" + String(s % 60).padStart(2, "0");
  };
  const fmtBytes = (n) => {
    if (!n) return "0 B";
    const u = ["B", "KB", "MB", "GB", "TB"]; let i = 0, v = n;
    while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
    return (i === 0 ? v : v.toFixed(1)) + " " + u[i];
  };
  // 최근 5초 구간 속도로 남은 시간을 추정한다 (전체 평균보다 실제에 가깝다).
  function etaInfo(job) {
    if (!job.bytes || !(job.totalBytes > 0) || job.doneBytes == null) return null;
    const now = Date.now();
    job.samples = (job.samples || []).filter((x) => now - x.t <= 5000);
    job.samples.push({ t: now, b: job.doneBytes });
    const first = job.samples[0];
    const dt = (now - first.t) / 1000;
    let rate = dt >= 0.5 ? (job.doneBytes - first.b) / dt : 0;
    if (!(rate > 0)) {
      const elapsed = (now - job.startedAt) / 1000;
      rate = elapsed > 0.5 ? job.doneBytes / elapsed : 0;
    }
    if (!(rate > 0)) return { rate: 0, etaMs: null };
    const remain = Math.max(0, job.totalBytes - job.doneBytes);
    return { rate, etaMs: remain / rate * 1000 };
  }
  function render() {
    if (!cur) { if (box) box.hidden = true; return; }
    ensure(); box.hidden = false;
    box.className = "oma-prog" + (cur.bytes ? " is-job" : "") +
      (cur.mode === "done" ? " is-done" : cur.mode === "error" ? " is-error" : "");
    box.querySelector(".oma-prog-title").textContent =
      (cur.mode === "done" ? L().done + " · " : cur.mode === "error" ? L().error + " · " : "") + cur.title;
    box.querySelector(".oma-prog-current").textContent = cur.current || "";
    const fill = box.querySelector(".oma-prog-fill");
    const pct = cur.mode === "done" ? 100
      : (cur.bytes && cur.totalBytes > 0 && cur.doneBytes != null)
        ? Math.min(99, Math.floor(cur.doneBytes * 100 / cur.totalBytes))
        : (cur.total > 0 && cur.done != null) ? Math.min(100, Math.round(cur.done * 100 / cur.total)) : null;
    fill.className = "oma-prog-fill" + (pct == null && cur.mode === "run" ? " indeterminate" : "");
    fill.style.width = pct == null ? "" : pct + "%";
    const parts = [];
    if (cur.bytes && cur.totalBytes > 0) {
      parts.push(fmtBytes(cur.doneBytes || 0) + " / " + fmtBytes(cur.totalBytes));
      if (cur.totalFiles > 0) parts.push(L().files + " " + (cur.doneFiles || 0) + " / " + cur.totalFiles);
    } else if (cur.total > 0) parts.push((cur.done || 0) + " / " + cur.total);
    else if (cur.done != null && cur.done > 0) parts.push(String(cur.done));
    if (pct != null && cur.mode === "run") parts.push(pct + "%");
    if (cur.mode === "run") {
      const eta = etaInfo(cur);
      if (eta && eta.rate > 0) {
        parts.push(L().speed + " " + fmtBytes(eta.rate) + "/s");
        if (eta.etaMs != null) parts.push(L().eta + " " + fmtElapsed(eta.etaMs) + (ko() ? " 남음" : " left"));
      }
      parts.push(cur.cancelling ? L().cancelling : L().working);
    }
    parts.push(L().elapsed + " " + fmtElapsed((cur.finishedAt || Date.now()) - cur.startedAt));
    box.querySelector(".oma-prog-meta").textContent = parts.join(" · ");
    const btn = box.querySelector(".oma-prog-close");
    btn.textContent = "✕ " + L().close;
    btn.hidden = cur.mode === "run";
    const cancelBtn = box.querySelector(".oma-prog-cancel");
    cancelBtn.textContent = cur.cancelling ? L().cancelling : L().cancel;
    cancelBtn.disabled = !!cur.cancelling;
    cancelBtn.hidden = !(cur.mode === "run" && cur.onCancel);
  }
  function armTick() {
    if (tick) return;
    tick = setInterval(() => { if (cur && cur.mode === "run") render(); }, 500);
  }
  function dismiss() {
    cur = null; clearTimeout(autoHide);
    if (bg && bg.mode === "run") { cur = bg; bg = null; }
    render();
  }
  function finish(job, mode, msg) {
    job.mode = mode; job.finishedAt = Date.now();
    if (msg) job.current = String(msg);
    if (mode === "done" && job.total > 0) job.done = job.total;
    if (bg === job) bg = null;
    if (cur === job) {
      render(); clearTimeout(autoHide);
      if (mode === "done") autoHide = setTimeout(dismiss, 8000);
    } else if (!cur) { cur = job; finish(job, mode, msg); }
    // else: a foreground notice is showing; this background result is
    // dropped rather than overwriting it (status bar still has the text).
  }
  function start(title, opts = {}) {
    const job = { title: String(title || ""), current: opts.current || "",
      done: opts.done != null ? opts.done : (opts.total > 0 ? 0 : null),
      total: opts.total || 0, mode: "run", startedAt: Date.now(), finishedAt: 0,
      background: !!opts.background, bytes: !!opts.bytes, onCancel: opts.onCancel || null,
      cancelling: false, doneBytes: 0, totalBytes: 0, doneFiles: 0, totalFiles: 0, samples: [] };
    if (job.background && cur) { bg = job; }
    else { cur = job; clearTimeout(autoHide); render(); }
    armTick();
    return {
      update(done, total, current) {
        if (done != null) job.done = done;
        if (total != null) job.total = total;
        if (current != null) job.current = String(current);
        if (cur === job) render();
      },
      updateBytes(p) {
        if (!p) return;
        job.doneBytes = p.done_bytes || 0; job.totalBytes = p.total_bytes || 0;
        job.doneFiles = p.done_files || 0; job.totalFiles = p.total_files || 0;
        if (p.current) job.current = String(p.current);
        if (cur === job) render();
      },
      setTitle(t2) { job.title = String(t2); if (cur === job) render(); },
      done(msg) { finish(job, "done", msg); },
      error(msg) { finish(job, "error", msg); },
      hide() { if (bg === job) bg = null; if (cur === job) dismiss(); },
    };
  }
  async function wrap(title, fn, opts = {}) {
    const h = start(title, opts);
    try {
      const r = await fn(h);
      h.done(typeof opts.doneMsg === "function" ? opts.doneMsg(r) : opts.doneMsg);
      return r;
    } catch (e) { h.error(String(e)); throw e; }
  }
  return { start, wrap,
    update(d, t2, c) { if (cur && cur.mode === "run") { if (d != null) cur.done = d; if (t2 != null) cur.total = t2; if (c != null) cur.current = String(c); render(); } },
    updateBytes(p) {
      if (cur && cur.mode === "run" && cur.bytes && p) {
        cur.doneBytes = p.done_bytes || 0; cur.totalBytes = p.total_bytes || 0;
        cur.doneFiles = p.done_files || 0; cur.totalFiles = p.total_files || 0;
        if (p.current) cur.current = String(p.current);
        render();
      }
    },
    done(msg) { if (cur) finish(cur, "done", msg); else { const h = start(msg || L().done); h.done(msg); } },
    error(msg) { if (cur) finish(cur, "error", msg); else { const h = start(L().error); h.error(msg); } },
    hide() { dismiss(); },
    isRunning() { return !!(cur && cur.mode === "run"); } };
})();
// withGlobalTauri 끔: 내부 IPC로 직접 호출 (CSP 제한 정책과 함께)
const invoke = (cmd, args) => window.__TAURI_INTERNALS__.invoke(cmd, args || {});
const listen = (event, handler) => window.__TAURI_INTERNALS__.invoke('plugin:event|listen', {
  event, target: { kind: 'Any' },
  handler: window.__TAURI_INTERNALS__.transformCallback(handler),
});
listen('job-progress', (event) => OMAProgress.updateBytes(event.payload));

let settings = null;
let archive = null;        // ArchiveInfo
let cwd = '';              // 압축 안 현재 폴더 ('' 또는 'a/b/')
let selected = new Set();  // 선택한 항목 이름들
let lastClicked = null;
let sortKey = 'name', sortAsc = true;
let visibleRows = [];      // 현재 화면 행 [{entry, displayName, isFolderRow}]
let navBack = [];          // 폴더 뒤로 가기 기록 (마우스 뒤로 버튼/Alt+←)
let navForward = [];       // 폴더 앞으로 가기 기록 (마우스 앞으로 버튼/Alt+→)
let collapsedFolders = new Set(); // 트리에서 접어 둔 폴더 이름들
let listMode = 'folder';   // 'folder'=현재 폴더의 직속 항목만(기본), 'all'=전체 트리

const $ = (s) => document.querySelector(s);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const ARCHIVE_RE = /\.(zip|jar|war|tar|tgz|tbz2?|txz|tzst|tar\.gz|tar\.bz2|tar\.xz|tar\.zst|gz|bz2|xz|zst|7z|rar|iso|cab|arj|lzh|lha)(\.\d{3})?$/i;

function fmtSize(n) {
  if (!n) return '0 B';
  const u = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0; let v = n;
  while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
  return (i === 0 ? v : v.toFixed(1)) + ' ' + u[i];
}
function fmtDate(secs) {
  if (!secs) return '';
  const d = new Date(secs * 1000);
  const p = (x) => String(x).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}
function baseName(p) { return p.replace(/\/+$/, '').split('/').pop() || p; }
// 압축 옵션(설정값): 분할 GB 0~5, 수준 1/3/9, 압축된 파일 저장만
function compressOptions() {
  return {
    split_bytes: (settings.split_gb || 0) * 1024 * 1024 * 1024,
    level: settings.zstd_level || 1,
    skip_compressed: settings.skip_compressed !== false,
    password: settings._password || '',
    threads: settings.zstd_threads || 0,
    exclude_patterns: settings.exclude_patterns || [],
    profile: settings.profile || '',
    each_folder: !!settings._each_folder,
  };
}
function optionsHtml(prefix) {
  const splitOpts = [0, 1, 2, 3, 4, 5].map((g) =>
    `<option value="${g}" ${Number(settings.split_gb) === g ? 'selected' : ''}>${g === 0 ? t('분할 안 함', 'No split') : g + 'GB ' + t('분할', 'split')}</option>`).join('');
  const levelOpts = [1, 3, 9].map((l) =>
    `<option value="${l}" ${Number(settings.zstd_level) === l ? 'selected' : ''}>${t('수준', 'Level')} ${l}${l === 1 ? ' (' + t('빠름', 'fast') + ')' : l === 9 ? ' (' + t('작게', 'small') + ')' : ''}</option>`).join('');
  return `<div class="row" style="margin-top:6px;flex-wrap:wrap;gap:6px">
      <select id="${prefix}-split" style="flex:0 0 150px" title="${t('tar.zst 분할 크기 (이름.tar.zst.001, .002…)', 'tar.zst split size (name.tar.zst.001, .002…)')}">${splitOpts}</select>
      <select id="${prefix}-level" style="flex:0 0 150px" title="${t('tar.zst 압축 수준', 'tar.zst compression level')}">${levelOpts}</select>
      <label style="display:flex;align-items:center;gap:4px"><input type="checkbox" id="${prefix}-skip" ${settings.skip_compressed !== false ? 'checked' : ''}> ${t('압축된 파일은 저장만 (zip·mp4·jpg 등)', 'Store already-compressed files (zip/mp4/jpg…)')}</label>
    </div>
    <div class="row" style="margin-top:6px;flex-wrap:wrap;gap:6px">
      <input type="password" id="${prefix}-password" placeholder="${t('암호 (AES-256 zip·7z, 비우면 없음)', 'Password (AES-256 zip/7z)')}" style="flex:1 1 200px">
      <label style="display:flex;align-items:center;gap:4px"><input type="checkbox" id="${prefix}-keyring"> ${t('암호 키링 저장', 'Save to keyring')}</label>
      <select id="${prefix}-threads" style="flex:0 0 130px" title="zstd 스레드 수">${[0,1,2,4,8,16].map((n) => `<option value="${n}" ${Number(settings.zstd_threads||0)===n?'selected':''}>${n===0?t('스레드 자동','Threads auto'):t('스레드 ','Threads ')+n}</option>`).join('')}</select>
      <select id="${prefix}-profile" style="flex:0 0 130px">${['빠름','균형','작게','보관'].map((n) => `<option ${settings.profile===n?'selected':''}>${n}</option>`).join('')}</select>
      <label style="display:flex;align-items:center;gap:4px"><input type="checkbox" id="${prefix}-each"> ${t('폴더마다 별도 압축', 'Each folder separately')}</label>
    </div>
    <input type="text" id="${prefix}-exclude" placeholder="${t('제외 패턴 (쉼표 구분, 예: *.log, node_modules)', 'Exclude patterns (comma separated)')}" value="${esc((settings.exclude_patterns||[]).join(', '))}" style="margin-top:6px">
    <p class="dim">${t('분할·수준·저장만은 tar.zst에서 적용돼요. 분할 조각은 .001을 열면 나머지를 자동으로 찾아 풀어요.', 'Split/level/store apply to tar.zst. Open the .001 part and the rest are found automatically.')}</p>
    <div class="split-guide" id="${prefix}-split-guide"></div>`;
}

function splitGuideText(gb) {
  if (!gb) return t('분할 안 함: 파일 하나로 저장됩니다.', 'No split: saved as a single file.');
  return t(`파일 분할 안내: 조각 크기 ${gb}GB, 이름은 이름.tar.zst.001, .002, .003… 순서로 만들어집니다. 조각 개수는 압축된 전체 크기를 ${gb}GB로 나눈 값(올림)이라 압축이 끝나야 확정됩니다. 합칠 때는 모든 조각을 같은 폴더에 두고 .001 파일을 열면 나머지를 자동으로 찾아 풉니다. 조각이 하나라도 빠지면 열 수 없으니 전부 함께 보관·전송하세요.`,
    `Split guide: part size ${gb}GB, named name.tar.zst.001, .002, .003… The number of parts is the compressed size divided by ${gb}GB (rounded up), so it is known only after compression. To join, keep all parts in one folder and open the .001 file; the rest are found automatically. If any part is missing it cannot be opened, so keep and send all parts together.`);
}
function wireSplitGuide(m, prefix) {
  const sel = m.querySelector(`#${prefix}-split`);
  const guide = m.querySelector(`#${prefix}-split-guide`);
  if (!sel || !guide) return;
  const update = () => { guide.textContent = splitGuideText(Number(sel.value)); };
  sel.addEventListener('change', update);
  update();
}
async function showSplitDone(dest, gb) {
  // 분할 압축 완료 안내: 실제 조각 개수·크기와 합치는 방법
  const parent = dest.includes('/') ? dest.slice(0, dest.lastIndexOf('/')) || '/' : '.';
  const base = baseName(dest).replace(/\.\d{3}$/, '');
  let lines = [];
  try {
    const listing = await invoke('list_dir', { path: parent });
    const re = new RegExp('^' + base.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + '\\.\\d{3}$');
    const parts = (listing.entries || []).filter((e) => re.test(e.name)).sort((a, b) => a.name.localeCompare(b.name));
    lines = parts.map((e) => `${e.name} (${fmtSize(e.size)})`);
  } catch (e) { /* 목록 실패 시 안내만 */ }
  const count = lines.length;
  showText(t('파일 분할 완료 안내', 'Split complete'),
    t(`조각 크기 ${gb}GB로 ${count ? count + '개' : ''} 조각이 만들어졌습니다.\n`, `Created ${count ? count + ' ' : ''}parts of ${gb}GB each.\n`)
    + (lines.length ? lines.join('\n') + '\n\n' : '\n')
    + t('합치는 방법: 모든 조각을 같은 폴더에 두고 .001 파일을 열면 나머지를 자동으로 찾아 풉니다. 도구 메뉴의 분할 합치기로 하나의 파일로 합칠 수도 있습니다. 조각이 하나라도 빠지면 열 수 없으니 전부 함께 보관·전송하세요.',
        'To join: keep all parts in one folder and open the .001 file; the rest are found automatically. You can also join them into one file from the Tools menu. If any part is missing it cannot be opened, so keep and send all parts together.'));
}
function missingPartsGuide(missing) {
  return t('빠진 분할 조각이 있어 열 수 없습니다. 아래 조각을 같은 폴더에 넣어 주세요:\n', 'Missing split parts; cannot open. Put these parts in the same folder:\n')
    + missing.join('\n')
    + t('\n\n분할 파일은 .001부터 마지막 조각까지 전부 있어야 열립니다. 조각 이름(이름.tar.zst.001, .002…)을 바꾸지 말고 같은 폴더에 함께 두세요.',
        '\n\nA split archive needs every part from .001 to the last. Keep the original names (name.tar.zst.001, .002…) together in one folder.');
}

function readOptions(m, prefix) {
  settings.split_gb = Number(m.querySelector(`#${prefix}-split`).value);
  settings.zstd_level = Number(m.querySelector(`#${prefix}-level`).value);
  settings.skip_compressed = m.querySelector(`#${prefix}-skip`).checked;
  const pw = m.querySelector(`#${prefix}-password`);
  settings._password = pw ? pw.value : '';
  const th = m.querySelector(`#${prefix}-threads`);
  if (th) settings.zstd_threads = Number(th.value);
  const pf = m.querySelector(`#${prefix}-profile`);
  if (pf) { settings.profile = pf.value;
    if (pf.value === '빠름') settings.zstd_level = 1;
    if (pf.value === '작게' || pf.value === '보관') settings.zstd_level = 9; }
  const ex = m.querySelector(`#${prefix}-exclude`);
  if (ex) settings.exclude_patterns = ex.value.split(',').map((x) => x.trim()).filter(Boolean);
  const each = m.querySelector(`#${prefix}-each`);
  settings._each_folder = !!(each && each.checked);
  const kr = m.querySelector(`#${prefix}-keyring`);
  if (kr && kr.checked && settings._password) invoke('keyring_store', { password: settings._password }).catch((e) => status(String(e), true));
  return compressOptions();
}

// ---------- 언어 (기본 영어, 설정에서 한국어) ----------
let currentLang = 'en';
// ---------- 테마 (BuffloTree v8 공통 6종: 어두운 3 + 차분한 3) ----------
const THEMES = ['dark-green', 'navy', 'dark-gray', 'caramel', 'light-gray', 'slate'];
const THEME_NAMES = {
  en: { dark: 'Dark', calm: 'Calm', names: { 'dark-green': 'Dark Green', navy: 'Navy', 'dark-gray': 'Dark Gray', caramel: 'Cafe Caramel', 'light-gray': 'Light Gray', slate: 'Slate Blue' } },
  ko: { dark: '어두운', calm: '차분한', names: { 'dark-green': '다크그린', navy: '곤색', 'dark-gray': '다크그레이', caramel: '카페 카라멜', 'light-gray': '연한그레이', slate: '슬레이트 블루' } },
};
let currentTheme = THEMES.includes(localStorage.getItem('bufflozip-theme')) ? localStorage.getItem('bufflozip-theme') : 'caramel';
function applyTheme(name) {
  currentTheme = THEMES.includes(name) ? name : 'caramel';
  document.documentElement.dataset.theme = currentTheme;
  try { localStorage.setItem('bufflozip-theme', currentTheme); } catch (e) { /* 무시 */ }
  const sel = $('#theme'); if (sel) sel.value = currentTheme;
}
function relabelThemeOptions() {
  const names = THEME_NAMES[currentLang] || THEME_NAMES.en;
  const dark = $('#themeDark'), calm = $('#themeCalm');
  if (dark) dark.label = names.dark;
  if (calm) calm.label = names.calm;
  document.querySelectorAll('#theme option').forEach((o) => { o.textContent = names.names[o.value] || o.value; });
  const sel = $('#theme'); if (sel) sel.value = currentTheme;
  const lang = $('#lang'); if (lang) lang.value = currentLang;
}
applyTheme(currentTheme);
const I18N_PAIRS = [
  ['클릭하면 선택한 파일(없으면 전체)을 묻지 않고 덮어쓰며 풉니다. 오른쪽 클릭으로 경로 설정', 'Click to extract selected files (all if none) here, overwriting without asking. Right-click to set the path'],
  ['클릭하면 그 폴더에 압축 파일을 저장합니다. 파일을 끌어다 놓으면 바로 압축합니다', 'Click to save an archive in this folder. Drop files here to compress them right away'],
  ['선택한 파일 풀기 (없으면 전체)', 'Extract selected files (all if none selected)'],
  ['압축이 깨지지 않았는지 테스트', 'Test whether the archive is intact'],
  ['보이는 파일 전체 선택 (Ctrl+A)', 'Select all visible files (Ctrl+A)'],
  ['deploy.sh 지금 실행 (하단 CLI 창)', 'Run deploy.sh now (CLI panel below)'],
  ['하단 CLI 창 열기/닫기 (Ctrl+`)', 'Open/close CLI panel below (Ctrl+`)'],
  ['열린 압축에 파일 추가', 'Add files to the open archive'],
  ['선택한 파일 삭제 (Del)', 'Delete selected files (Del)'],
  ['압축 파일 열기 (Ctrl+O)', 'Open archive (Ctrl+O)'],
  ['새 압축 만들기 (Ctrl+N)', 'Create new archive (Ctrl+N)'],
  ['풀기 경로 설정 (10개)', 'Extract path settings (10)'],
  ['deploy.sh 자동 실행 설정', 'deploy.sh auto-run settings'],
  ['CLI 창 열기/닫기', 'Open/close CLI panel'],
  ['새 압축 만들기', 'Create new archive'],
  ['압축 파일 열기', 'Open archive'],
  ['파일/폴더 선택', 'Select files/folders'],
  ['압축할 파일/폴더', 'Files/folders to compress'],
  ['＋ 파일/폴더 추가', '＋ Add files/folders'],
  ['저장할 곳 (북마크)', 'Save to (bookmark)'],
  ['파일 이름 · 형식', 'File name · Format'],
  ['아직 없어요. 추가 버튼을 누르거나 창에 파일을 끌어다 놓으세요.', 'Nothing yet. Click Add or drop files into the window.'],
  ['전체 파일을 풉니다.', 'All files will be extracted.'],
  ['같은 이름이 있으면', 'If a file with the same name exists,'],
  ['묻지 않고 덮어씁니다.', 'it will be overwritten without asking.'],
  ['폴더 경로 (직접 입력하거나 찾아보기)', 'Folder path (type it or browse)'],
  ['풀기 후 바로 실행 (선택하거나 직접 입력, 비우면 실행 안 함)', 'Run right after extracting (choose or type; leave empty for none)'],
  ['이 경로로 풀기가 끝나면 위 명령을 푼 폴더에서 하단 CLI 창으로 바로 실행합니다.', 'When extraction to this path finishes, the command above runs in the extracted folder in the CLI panel below.'],
  ['예: deploy.sh로 업로드/배포, cargo run', 'e.g. upload/deploy with deploy.sh, cargo run'],
  ['풀기 경로 10개 설정', 'Extract path settings (10)'],
  ['버튼을 클릭하면 그 폴더에 묻지 않고 덮어쓰며 풉니다. 단축키는 Ctrl+1~0입니다.', 'Click a button to extract to that folder, overwriting without asking. Shortcuts are Ctrl+1–0.'],
  ['실행 명령을 적어 두면 풀기가 끝난 뒤 그 명령까지 한 번에 실행합니다.', 'If you set a run command, it runs right after extraction finishes.'],
  ['풀기 후 실행 (선택/입력)', 'Run after extracting (choose/type)'],
  ['압축 풀기가', 'When extraction'],
  ['문제없이 끝나면', 'finishes without problems'],
  ['아래 명령을 하단 CLI 창에서 바로 실행합니다.', 'the command below runs right away in the CLI panel.'],
  ['풀기 후 자동 실행', 'Run automatically after extracting'],
  ['실행 명령 (선택하거나 직접 입력)', 'Run command (choose or type)'],
  ['작업 폴더 (비우면 압축 푼 폴더)', 'Working folder (empty = extracted folder)'],
  ['압축 파일을 이 창에 끌어다 놓거나', 'Drop an archive file into this window or click'],
  ['일반 파일을 끌어다 놓으면 새 압축 만들기가 열립니다.', 'Dropping regular files opens Create new archive.'],
  ['열린 압축에서 파일을 선택해', 'Select files in the open archive and drop them on an'],
  ['에 끌어다 놓거나', 'extract path button or drag them out to'],
  ['창 밖 파일관리자로 끌어내면 바로 풀립니다. 중복은 묻지 않고 덮어씁니다.', 'a file manager to extract right away. Existing files are overwritten without asking.'],
  ['파일을 북마크에', 'Drop files on'],
  ['끌어다 놓으면', 'a bookmark to'],
  ['바로 압축돼요', 'compress right away'],
  ['명령 입력 후 Enter (예: ./deploy.sh)', 'Type a command and press Enter (e.g. ./deploy.sh)'],
  ['전체 선택/해제 (Ctrl+A)', 'Select/deselect all (Ctrl+A)'],
  ['파일 이름 찾기', 'Find file name'],
  ['＋ 북마크 추가', '＋ Add bookmark'],
  ['북마크 설정', 'Bookmark settings'],
  ['북마크 추가', 'Add bookmark'],
  ['북마크 수정', 'Edit bookmark'],
  ['압축 테스트', 'Test archive'],
  ['압축 정보', 'Archive info'],
  ['압축 풀기…', 'Extract…'],
  ['압축 풀기', 'Extract archive'],
  ['파일 추가…', 'Add files…'],
  ['선택 삭제', 'Delete selected'],
  ['모두 선택', 'Select all'],
  ['선택 해제 (Esc)', 'Clear selection (Esc)'],
  ['선택 해제', 'Clear selection'],
  ['선택 반전', 'Invert selection'],
  ['OMA-Zip 사용법', 'How to use OMA-Zip'],
  ['먼저 압축 파일을 여세요', 'Open an archive file first'],
  ['삭제할 파일을 선택하세요', 'Select files to delete'],
  ['압축할 파일을 먼저 추가하세요', 'Add files to compress first'],
  ['저장할 곳과 파일 이름을 입력하세요', 'Enter a destination and file name'],
  ['폴더 경로를 입력하세요', 'Enter a folder path'],
  ['풀 폴더를 입력하세요', 'Enter an extract folder'],
  ['새 폴더 이름', 'New folder name'],
  ['폴더 선택', 'Select folder'],
  ['직접 지정…', 'Custom…'],
  ['직접 입력…', 'Custom command…'],
  ['실행 안 함', 'Do not run'],
  ['예: 다운로드', 'e.g. Downloads'],
  ['예: ./deploy.sh', 'e.g. ./deploy.sh'],
  ['예: ~/tree', 'e.g. ~/tree'],
  ['/home/.../폴더', '/home/.../folder'],
  ['~/폴더', '~/folder'],
  ['찾아보기', 'Browse'],
  ['압축하기', 'Compress'],
  ['지금 실행', 'Run now'],
  ['출력 지우기', 'Clear output'],
  ['접기/펴기', 'Collapse/expand'],
  ['닫기 (Ctrl+`)', 'Close (Ctrl+`)'],
  ['⬆ 위로', '⬆ Up'],
  ['새 폴더', 'New folder'],
  ['새 압축', 'New archive'],
  ['폴더 경로', 'Folder path'],
  ['풀 폴더', 'Extract folder'],
  ['압축된 크기', 'Compressed size'],
  ['원래 크기', 'Original size'],
  ['파일 수', 'Files'],
  ['형식', 'Format'],
  ['수정일', 'Modified'],
  ['종류', 'Type'],
  ['비율', 'Ratio'],
  ['크기', 'Size'],
  ['이름', 'Name'],
  ['북마크', 'Bookmarks'],
  ['압축 저장', 'Save archive'],
  ['풀기 경로 버튼', 'extract path button'],
  ['풀기 경로 저장했어요', 'Extract paths saved'],
  ['북마크 저장했어요', 'Bookmark saved'],
  ['풀기 경로', 'Extract path'],
  ['풀기 후 실행', 'Run after extracting'],
  ['자동 실행 켬: 풀기 후', 'Auto-run on: after extracting,'],
  ['자동 실행 껐어요', 'Auto-run off'],
  ['여는 중:', 'Opening:'],
  ['안을 바로 보여줍니다', 'showing its contents directly'],
  ['푸는 중 →', 'Extracting to'],
  ['풀었어요:', 'Extracted:'],
  ['압축 중 →', 'Compressing to'],
  ['압축했어요:', 'Compressed:'],
  ['추가 중', 'Adding'],
  ['추가했어요:', 'Added:'],
  ['삭제 중', 'Deleting'],
  ['삭제했어요', 'Deleted'],
  ['테스트 중', 'Testing'],
  ['테스트 결과:', 'Test result:'],
  ['닫았어요', 'Closed'],
  ['전체 선택:', 'Selected all:'],
  ['선택 해제했어요', 'Selection cleared'],
  ['선택 반전:', 'Inverted selection:'],
  ['열었어요 (임시 폴더)', 'opened (temporary folder)'],
  ['중복은 덮어씀', 'overwriting duplicates'],
  ['폴더 중복 없이 내용만', 'contents only, without duplicating the folder'],
  ['드래그 시작됨 (직접 추출) — Dolphin·바탕화면에 놓으면 묻지 않고 바로 풀립니다', 'Drag started (direct extract) — drop on Dolphin or the desktop to extract without asking'],
  ['드래그 시작됨 (복사 방식', 'Drag started (copy mode'],
  ['중복 파일 팝업이 뜰 수 있어요', 'a duplicate-file popup may appear'],
  ['드래그 꺼내기 시작 실패 (GTK가 드래그를 시작하지 못했어요). 경로 버튼에 놓으면 바로 풀립니다', 'Could not start drag-out (GTK did not start the drag). Drop on a path button to extract right away'],
  ['바로 풀었어요 ✔', 'Extracted directly ✔'],
  ['바로 풀기 실패:', 'Direct extract failed:'],
  ['놓았어요 — 바로 푸는 중…', 'Dropped — extracting now…'],
  ['드래그를 취소했어요', 'Drag cancelled'],
  ['파일관리자에 놓았어요 ✔ (복사 방식)', 'Dropped on the file manager ✔ (copy mode)'],
  ['경로 버튼/북마크에 놓으면 바로 풀기, 창 밖으로 끌면 파일관리자로 꺼내기', 'drop on a path button/bookmark to extract, or drag out to a file manager'],
  ['CLI 완료 ✔', 'CLI done ✔'],
  ['CLI 종료:', 'CLI exited:'],
  ['CLI 오류:', 'CLI error:'],
  ['실행 중…', 'Running…'],
  ['완료 ✔', 'Done ✔'],
  ['중지됨', 'Stopped'],
  ['실패 (코드', 'Failed (code'],
  ['중지 오류:', 'Stop error:'],
  ['deploy 실행:', 'Running deploy:'],
  ['오류:', 'Error:'],
  ['저장했어요', 'saved'],
  ['선택됨', 'selected'],
  ['사용법', 'How to use'],
  ['도움말', 'Help'],
  ['편집', 'Edit'],
  ['도구', 'Tools'],
  ['설정', 'Settings'],
  ['열기…', 'Open…'],
  ['열기', 'Open'],
  ['닫기', 'Close'],
  ['파일', 'File'],
  ['풀기', 'Extract'],
  ['추가', 'Add'],
  ['삭제', 'Delete'],
  ['테스트', 'Test'],
  ['정보', 'Info'],
  ['전체선택', 'Select all'],
  ['해제', 'Clear'],
  ['지우기', 'Clear'],
  ['실행', 'Run'],
  ['중지', 'Stop'],
  ['준비', 'Ready'],
  ['취소', 'Cancel'],
  ['선택', 'Select'],
  ['빼기', 'Remove'],
  ['비우기', 'Clear'],
  ['저장', 'Save'],
  ['를 누르세요.', '.'],
  ['를 풉니다.', 'will be extracted.'],
  // 사용법 본문
  ['압축 파일을 창에 끌어다 놓거나 열기 버튼. zip, tar, tar.gz, tar.bz2, tar.xz, tar.zst, gz 등. 7z/rar는 p7zip이나 bsdtar가 있으면 열립니다. 열면 최상위 첫 폴더만 나오고, 폴더를 더블클릭하면 그 안이 보입니다. [전체 목록]으로 트리 전체를 볼 수 있습니다.', 'Drop an archive into the window or use the Open button. zip, tar, tar.gz, tar.bz2, tar.xz, tar.zst, gz, etc. 7z/rar open if p7zip or bsdtar is available. Opening shows only the top-level folder; double-click it to go inside. Use [Full list] for the whole tree.'],
  ['바로 풀기', 'Extract right away'],
  ['파일 선택 후', 'Select files, then click an'],
  ['클릭이나', 'button or press'],
  ['선택이 없으면 전체. 중복은 묻지 않고 덮어씁니다. 경로 버튼 오른쪽 클릭으로 10개까지 저장(단축키 Ctrl+1~0).', 'All files if none are selected. Existing files are overwritten without asking. Right-click a path button to save up to 10 paths (shortcuts Ctrl+1-0).'],
  ['드래그 풀기', 'Extract by dragging'],
  ['선택한 파일을 경로 버튼/북마크에 끌어다 놓으면 바로 풀리고, 창 밖 파일관리자(Dolphin·바탕화면)로 끌어내면 그 폴더에 묻지 않고 바로 풀립니다.', 'Drop selected files on a path button/bookmark to extract right away, or drag them out to a file manager (Dolphin/desktop) to extract there without asking.'],
  ['왼쪽', 'Click a bookmark on the left to open the save-archive window for that folder, or drop files on a bookmark to compress them into a zip right away.'],
  ['클릭하면 그 폴더에 압축 저장 창이 열리고, 파일을 북마크에 끌어다 놓으면 바로 zip으로 압축됩니다.', ''],
  ['추가/삭제', 'Add/delete'],
  ['열린 압축에 파일 추가, 선택 삭제 (zip·tar 계열).', 'Add files to the open archive and delete selected files (zip/tar family).'],
  ['마우스 뒤로/앞으로', 'Mouse back/forward'],
  ['폴더 이동 기록을 오갑니다 (Alt+←/→, Backspace도 뒤로). 파일 선택 창에서는 위 폴더로 갑니다.', 'Move through folder history (Alt+←/→, Backspace also goes back). In the file picker it goes to the parent folder.'],
  ['여러 개 선택', 'Selecting many files'],
  ['체크박스, Ctrl+클릭, Shift+클릭(범위),', 'Checkboxes, Ctrl+click, Shift+click (range),'],
  ['전체 선택', 'select all'],
  ['Esc 해제, 편집 메뉴에서 선택 반전. 마우스로는', 'Esc to clear, invert selection in the Edit menu. With the mouse,'],
  ['빈 곳에서 끌면 범위 선택', 'drag on empty space for range selection'],
  [', 체크박스 열이나 Ctrl/Shift를 누른 채 행을 쓸어내려도 선택됩니다. 머리글 체크박스를 누르면 전체 선택/해제.', ', or sweep down rows in the checkbox column or while holding Ctrl/Shift. The header checkbox selects/deselects all.'],
  ['중복 폴더 방지', 'No duplicate folders'],
  ['압축 안에 최상위 폴더가 하나뿐이면 풀기 경로에 그 폴더를 또 만들지 않고 내용만 풉니다. 폴더를 끌어낼 때도 내용물을 직접 전달합니다.', 'If the archive has a single top-level folder, only its contents are extracted instead of recreating that folder. Dragging a folder out also passes its contents directly.'],
  ['풀기 경로를 오른쪽 클릭해 경로와 함께 deploy.sh·cargo run·env -u LD_LIBRARY_PATH -u WEBKIT_EXEC_PATH cargo run·install-appimage.sh 중 선택하거나 직접 입력해 저장하면, 그 경로로 풀기가 끝난 뒤 명령까지 한 번에 실행됩니다. 스크립트 파일이 풀기 경로에 없으면 내장 템플릿으로 만들어 주고, 이미 있으면 덮어쓰지 않습니다. 도구 메뉴의 전역 deploy 자동 실행도 그대로 쓸 수 있습니다.', 'Right-click an extract path and save a command with it (deploy.sh, cargo run, env -u LD_LIBRARY_PATH -u WEBKIT_EXEC_PATH cargo run, install-appimage.sh, or your own); after extraction to that path, the command runs right away. If the script file is missing in the extract path, it is created from a built-in template; existing files are never overwritten. The global deploy auto-run in the Tools menu still works too.'],
  ['아래에 떠 있는 창(Ctrl+`)에서 명령을 직접 실행하고 출력을 봅니다. 접기/닫기/중지 가능.', 'Run commands directly and see output in the floating panel below (Ctrl+`). Collapse/close/stop supported.'],
  ['멀티코어', 'Multi-core'],
  ['zip 압축/풀기는 파일마다 병렬, tar.gz/tar.bz2는 조각 병렬, tar.xz/tar.zst는 인코더 멀티스레드로 처리합니다.', 'zip compress/extract runs per file in parallel, tar.gz/tar.bz2 in chunked parallel, and tar.xz/tar.zst with encoder multithreading.'],
  ['설정은 ~/.config/bufflozip/settings.json 에 저장됩니다.', 'Settings are saved in ~/.config/bufflozip/settings.json.'],
  ['검사·정보', 'Check & info'],
  ['보기·찾기', 'View & search'],
  ['편집·변환', 'Edit & convert'],
  ['분할 파일', 'Split files'],
  ['풀기·실행', 'Extract & run'],
].sort((a, b) => b[0].length - a[0].length);
function t(ko, en) { return currentLang === 'ko' ? ko : en; }
function trText(s) {
  if (currentLang === 'ko' || typeof s !== 'string') return s;
  let out = s
    .replace(/선택한 (\d+)개를 압축에서 삭제할까요\?/g, 'Delete $1 selected items from the archive?')
    .replace(/파일 (\d+)개/g, '$1 files')
    .replace(/선택 (\d+)개/g, '$1 selected')
    .replace(/ 외 (\d+)개/g, ' and $1 more')
    .replace(/(\d+)코어 병렬/g, '$1-core parallel')
    .replace(/(\d+)개 선택됨/g, '$1 selected')
    .replace(/: (\d+)개/g, ': $1 items');
  for (const [ko, en] of I18N_PAIRS) {
    if (out.includes(ko)) out = out.split(ko).join(en);
  }
  return out;
}
const i18nOriginalText = new WeakMap();
const i18nOriginalAttrs = new WeakMap();
function applyI18n(root) {
  if (!root) return;
  const skip = (el) => el && el.closest && el.closest('#tbody,#title-path,#cli-out,#bookmarks,#slots,#breadcrumb');
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const nodes = [];
  while (walker.nextNode()) nodes.push(walker.currentNode);
  for (const node of nodes) {
    if (skip(node.parentElement)) continue;
    if (!i18nOriginalText.has(node)) i18nOriginalText.set(node, node.nodeValue);
    node.nodeValue = trText(i18nOriginalText.get(node));
  }
  if (root.querySelectorAll) {
    root.querySelectorAll('[title],[placeholder]').forEach((el) => {
      if (skip(el)) return;
      if (!i18nOriginalAttrs.has(el)) {
        i18nOriginalAttrs.set(el, { title: el.getAttribute('title'), placeholder: el.getAttribute('placeholder') });
      }
      const orig = i18nOriginalAttrs.get(el);
      if (orig.title != null) el.setAttribute('title', trText(orig.title));
      if (orig.placeholder != null) el.setAttribute('placeholder', trText(orig.placeholder));
    });
  }
}
function applyLanguage() {
  document.documentElement.lang = currentLang;
  applyI18n(document.body);
  // 도구모음 툴팁(data-tip)도 언어에 맞춰 바꾼다 (빠른 툴팁)
  document.querySelectorAll('[data-tip-src]').forEach((el) => { el.dataset.tip = trText(el.dataset.tipSrc); });
  relabelThemeOptions();
  if (settings) { renderSlots(); renderBookmarks(); renderList(); }
  const st = $('#status-left');
  if (st && st.dataset.source) st.textContent = trText(st.dataset.source);
  const cs = $('#cli-state');
  if (cs && cs.dataset.source) cs.textContent = trText(cs.dataset.source);
}
// 도구모음 title(느린 기본 툴팁)을 data-tip(빠른 마우스오버 툴팁)으로 바꾼다
document.querySelectorAll('#toolbar button[title]').forEach((b) => {
  b.dataset.tipSrc = b.title; b.dataset.tip = b.title; b.removeAttribute('title');
});

// ---------- v36: 업데이트 확인 / 백업 / 오류 로그 ----------
async function checkUpdateFlow(manual) {
  const url = (settings && settings.update_url || '').trim();
  if (!url) { if (manual) status(t('설정에서 업데이트 확인 URL을 먼저 입력하세요', 'Enter an update check URL in Settings first'), true); return null; }
  try {
    const info = await invoke('check_update', { url });
    if (info.update_available) {
      const mm = modal(`
        <h2>${t('새 버전이 있습니다', 'Update available')}</h2>
        <p>${t('현재', 'Current')} v${esc(info.current)} → ${t('새 버전', 'Latest')} v${esc(info.latest)}</p>
        ${info.notes ? `<p class="dim">${esc(info.notes)}</p>` : ''}
        <p class="dim">${t('자동으로 설치하지 않습니다. 다운로드 페이지를 열까요?', 'Nothing is installed automatically. Open the download page?')}</p>
        <div class="buttons">
          <button class="btn" id="upd-later">${t('나중에', 'Later')}</button>
          ${info.download_url ? `<button class="btn primary" id="upd-open">${t('다운로드 페이지 열기', 'Open download page')}</button>` : ''}
        </div>`);
      mm.querySelector('#upd-later').onclick = closeModal;
      const ob = mm.querySelector('#upd-open');
      if (ob) ob.onclick = async () => { try { await invoke('open_url', { url: info.download_url }); } catch (e) { status(String(e), true); } closeModal(); };
    } else if (manual) {
      status(t('최신 버전입니다 (v', 'You are up to date (v') + info.current + ')');
    }
    return info;
  } catch (e) {
    if (manual) status(String(e), true);
    return null;
  }
}
function wireV36Settings(m) {
  const result = m.querySelector('#set-v36-result');
  const show = (msg) => { if (result) result.textContent = msg; status(msg); };
  m.querySelector('#set-update-check').onclick = async () => {
    settings.update_url = m.querySelector('#set-update-url').value.trim();
    settings.update_check_on_start = m.querySelector('#set-update-start').checked;
    await saveSettings();
    const info = await checkUpdateFlow(true);
    if (info) show(info.update_available
      ? t('새 버전 v', 'New version v') + info.latest + t(' 이(가) 있습니다', ' is available')
      : t('최신 버전입니다 (v', 'You are up to date (v') + info.current + ')');
  };
  m.querySelector('#set-backup-export').onclick = async () => {
    try { show(t('백업 저장됨: ', 'Backup saved: ') + await invoke('export_settings_backup')); }
    catch (e) { show(String(e)); }
  };
  m.querySelector('#set-backup-import').onclick = async () => {
    const picked = await pickPath('files', settings.last_dir);
    const path = Array.isArray(picked) ? picked[0] : picked;
    if (!path) return;
    try {
      const pv = await invoke('preview_settings_import', { path });
      const mm = modal(`
        <h2>${t('백업 미리보기', 'Backup preview')}</h2>
        <p>${t('버전', 'Version')}: ${esc(pv.version || '-')} · ${t('테마', 'Theme')}: ${esc(pv.theme)} · ${t('언어', 'Language')}: ${esc(pv.language)} · ${t('기본 형식', 'Format')}: .${esc(pv.default_format)}</p>
        <p>${t('북마크', 'Bookmarks')} ${pv.bookmarks} · ${t('풀기 경로 채워짐', 'Extract paths filled')} ${pv.extract_slots_filled}/10 · ${t('최근 파일', 'Recent')} ${pv.recent_files} · ${t('즐겨찾기', 'Favorites')} ${pv.favorites}</p>
        <p class="dim">${t('복원하면 현재 설정은 settings.json.bak으로 백업한 뒤 교체됩니다.', 'Current settings are backed up to settings.json.bak before replacing.')}</p>
        <div class="buttons">
          <button class="btn" id="imp-cancel">${t('취소', 'Cancel')}</button>
          <button class="btn primary" id="imp-ok">${t('복원', 'Restore')}</button>
        </div>`);
      mm.querySelector('#imp-cancel').onclick = closeModal;
      mm.querySelector('#imp-ok').onclick = async () => {
        try {
          settings = await invoke('import_settings', { path });
          currentLang = settings.language === 'ko' ? 'ko' : 'en';
          if (THEMES.includes(settings.theme)) applyTheme(settings.theme);
          applyLanguage(); renderSlots(); renderBookmarks();
          closeModal();
          show(t('설정·북마크를 복원했어요', 'Settings/bookmarks restored'));
        } catch (e) { status(String(e), true); }
      };
    } catch (e) { show(String(e)); }
  };
  m.querySelector('#set-log-export').onclick = async () => {
    const mm = modal(`
      <h2>${t('오류 로그 내보내기', 'Export error log')}</h2>
      <p>${t('경로가 마스킹된 로그 복사본을 다운로드 폴더에 만듭니다. 자동으로 전송하지 않습니다. 직접 확인한 뒤 공유하세요.', 'Creates a path-masked copy of the log in Downloads. It is never sent automatically; review it before sharing.')}</p>
      <div class="buttons">
        <button class="btn" id="log-cancel">${t('취소', 'Cancel')}</button>
        <button class="btn primary" id="log-ok">${t('내보내기', 'Export')}</button>
      </div>`);
    mm.querySelector('#log-cancel').onclick = closeModal;
    mm.querySelector('#log-ok').onclick = async () => {
      try { show(t('로그 저장됨: ', 'Log saved: ') + await invoke('export_log')); }
      catch (e) { show(String(e)); }
      closeModal();
    };
  };
}

function settingsDialog() {
  const tabs = [
    ['general', t('일반', 'General')],
    ['compress', t('압축', 'Compress')],
    ['extract', t('풀기', 'Extract')],
    ['integration', t('연동', 'Integration')],
    ['backup', t('백업·업데이트', 'Backup & update')],
  ];
  const m = modal(`
    <h2>${t('설정', 'Settings')}</h2>
    <div class="set-tabs" role="tablist">${tabs.map(([id, name], i) => `<button class="set-tab${i === 0 ? ' active' : ''}" data-set-tab="${id}" role="tab">${name}</button>`).join('')}</div>
    <div class="set-panels">
    <section class="set-panel" data-set-panel="general">
    <label>${t('언어', 'Language')}</label>
    <select id="set-lang">
      <option value="en" ${currentLang === 'en' ? 'selected' : ''}>English</option>
      <option value="ko" ${currentLang === 'ko' ? 'selected' : ''}>한국어</option>
    </select>
    <p class="dim">${t('기본 언어는 영어입니다. 선택한 언어는 저장됩니다.', 'The default language is English. Your choice is saved.')}</p>
    <label>🎨 ${t('테마', 'Theme')}</label>
    <select id="set-theme">
      <optgroup label="${t('어두운', 'Dark')}">
        <option value="dark-green" ${currentTheme === 'dark-green' ? 'selected' : ''}>${t('다크그린', 'Dark Green')}</option>
        <option value="navy" ${currentTheme === 'navy' ? 'selected' : ''}>${t('곤색', 'Navy')}</option>
        <option value="dark-gray" ${currentTheme === 'dark-gray' ? 'selected' : ''}>${t('다크그레이', 'Dark Gray')}</option>
      </optgroup>
      <optgroup label="${t('차분한', 'Calm')}">
        <option value="caramel" ${currentTheme === 'caramel' ? 'selected' : ''}>${t('카페 카라멜', 'Cafe Caramel')}</option>
        <option value="light-gray" ${currentTheme === 'light-gray' ? 'selected' : ''}>${t('연한그레이', 'Light Gray')}</option>
        <option value="slate" ${currentTheme === 'slate' ? 'selected' : ''}>${t('슬레이트 블루', 'Slate Blue')}</option>
      </optgroup>
    </select>
    <p class="dim">${t('상단 오른쪽 한국어 옆에서도 바로 바꿀 수 있습니다. 어두운 3개와 차분한 3개, BuffloTree와 같은 테마입니다.', 'You can also change it at the top right, next to the language selector. Same 3 dark + 3 calm themes as BuffloTree.')}</p>
    </section>
    <section class="set-panel" data-set-panel="compress" hidden>
    <label>${t('기본 압축 형식', 'Default archive format')}</label>
    <select id="set-format">${['tar.zst', 'zip', '7z', 'tar.gz', 'tar.xz', 'tar.bz2', 'tar'].map((f) => `<option value="${f}" ${f === (settings.default_format || 'tar.zst') ? 'selected' : ''}>.${f}</option>`).join('')}</select>
    ${optionsHtml('set')}
    <p class="dim">${t('Dolphin 우클릭 압축은 이 설정대로 열려요. 이름만 넣고 압축하기를 누르면 분할 저장돼요.', 'Dolphin right-click compress opens with these settings. Type a name and press Compress to save split parts.')}</p>
    </section>
    <section class="set-panel" data-set-panel="extract" hidden>
    <label>${t('충돌 파일 처리', 'Conflict policy')}</label>
    <select id="set-policy">${[['ask','매번 묻기'],['overwrite','덮어쓰기'],['skip','건너뛰기'],['rename','이름 변경'],['newer','최신 파일만'],['trash','휴지통 백업 후 덮어쓰기']].map(([v,n]) => `<option value="${v}" ${(settings.conflict_policy||'ask')===v?'selected':''}>${n}</option>`).join('')}</select>
    <label style="display:flex;gap:4px;align-items:center"><input type="checkbox" id="set-after-open" ${settings.after_open_folder?'checked':''}> ${t('완료 후 폴더 열기', 'Open folder when done')}</label>
    <label style="display:flex;gap:4px;align-items:center"><input type="checkbox" id="set-after-notify" ${settings.after_notify!==false?'checked':''}> ${t('완료 알림', 'Completion notification')}</label>
    <label>${t('완료 후 스크립트 (선택)', 'Script after completion (optional)')}</label>
    <input type="text" id="set-after-script" value="${esc(settings.after_script||'')}" placeholder="./after.sh">
    </section>
    <section class="set-panel" data-set-panel="integration" hidden>
    <label>${t('Dolphin 우클릭 메뉴', 'Dolphin right-click menu')}</label>
    <div class="row" style="gap:6px;flex-wrap:wrap">
      <button class="btn" id="set-dolphin-install">${t('Dolphin 우클릭 메뉴 설치', 'Install Dolphin right-click menu')}</button>
      <button class="btn" id="set-dolphin-remove">${t('Dolphin 우클릭 메뉴 제거', 'Remove Dolphin right-click menu')}</button>
    </div>
    <p class="dim" id="set-dolphin-status"></p>
    </section>
    <section class="set-panel" data-set-panel="backup" hidden>
    <label>${t('업데이트 확인 URL (비우면 확인 안 함)', 'Update check URL (empty = off)')}</label>
    <input type="text" id="set-update-url" value="${esc(settings.update_url||'')}" placeholder="https://example.com/omazip-version.json" spellcheck="false">
    <label style="display:flex;gap:4px;align-items:center"><input type="checkbox" id="set-update-start" ${settings.update_check_on_start!==false?'checked':''}> ${t('시작할 때 업데이트 확인 (알림만, 강제 설치 없음)', 'Check for updates on start (notify only, never forced)')}</label>
    <div class="row" style="gap:6px;flex-wrap:wrap">
      <button class="btn" id="set-update-check">${t('지금 업데이트 확인', 'Check for updates now')}</button>
      <button class="btn" id="set-backup-export">${t('설정·북마크 백업 내보내기', 'Export settings/bookmarks backup')}</button>
      <button class="btn" id="set-backup-import">${t('백업 가져오기 (미리보기 후 복원)', 'Import backup (preview, then restore)')}</button>
      <button class="btn" id="set-log-export">${t('오류 로그 내보내기', 'Export error log')}</button>
    </div>
    <p class="dim" id="set-v36-result"></p>
    </section>
    </div>
    <div class="buttons">
      <button class="btn" id="set-cancel">${t('취소', 'Cancel')}</button>
      <button class="btn primary" id="set-ok">${t('저장', 'Save')}</button>
    </div>`);
  m.classList.add('settings-modal');
  m.querySelectorAll('[data-set-tab]').forEach((btn) => {
    btn.onclick = () => {
      m.querySelectorAll('[data-set-tab]').forEach((b) => b.classList.toggle('active', b === btn));
      m.querySelectorAll('[data-set-panel]').forEach((p) => { p.hidden = p.dataset.setPanel !== btn.dataset.setTab; });
    };
  });
  wireSplitGuide(m, 'set');
  m.querySelector('#set-cancel').onclick = closeModal;
  wireV36Settings(m);
  const dolphinStatus = async () => {
    const el = m.querySelector('#set-dolphin-status');
    try {
      const on = await invoke('dolphin_menu_status');
      el.textContent = on
        ? t('Dolphin 우클릭 메뉴 설치됨: 폴더이름.tar.zst로 압축하기 / 폴더이름.zip으로 압축하기 / 다음으로 압축하기...', 'Dolphin menu installed: compress to .tar.zst / .zip / Compress to...')
        : t('Dolphin 우클릭 메뉴가 설치되어 있지 않습니다.', 'Dolphin right-click menu is not installed.');
    } catch (e) { el.textContent = String(e); }
  };
  dolphinStatus();
  m.querySelector('#set-dolphin-install').onclick = async () => {
    try {
      settings.dolphin_menu = true;
      await invoke('install_dolphin_menu');
      status(t('Dolphin 우클릭 메뉴를 설치했어요', 'Dolphin menu installed'));
    } catch (e) { status(String(e), true); }
    dolphinStatus();
  };
  m.querySelector('#set-dolphin-remove').onclick = async () => {
    try {
      settings.dolphin_menu = false;
      await invoke('remove_dolphin_menu');
      status(t('Dolphin 우클릭 메뉴를 제거했어요', 'Dolphin menu removed'));
    } catch (e) { status(String(e), true); }
    dolphinStatus();
  };
  m.querySelector('#set-ok').onclick = async () => {
    settings.language = m.querySelector('#set-lang').value === 'ko' ? 'ko' : 'en';
    currentLang = settings.language;
    settings.theme = m.querySelector('#set-theme').value;
    applyTheme(settings.theme);
    settings.default_format = m.querySelector('#set-format').value;
    readOptions(m, 'set');
    settings.conflict_policy = m.querySelector('#set-policy').value;
    settings.after_open_folder = m.querySelector('#set-after-open').checked;
    settings.after_notify = m.querySelector('#set-after-notify').checked;
    settings.after_script = m.querySelector('#set-after-script').value.trim();
    settings.update_url = m.querySelector('#set-update-url').value.trim();
    settings.update_check_on_start = m.querySelector('#set-update-start').checked;
    await saveSettings();
    closeModal();
    applyLanguage();
    status(t('설정을 저장했어요', 'Settings saved'));
  };
}

function status(msg, isError) {
  if (isError) { try { invoke('log_error', { message: String(msg) }); } catch (_) {} }
  const el = $('#status-left');
  el.dataset.source = msg;
  el.textContent = trText(msg);
  el.className = isError ? 'error' : '';
}
async function busy(msg, fn, opts = {}) {
  status(msg + ' …');
  const prog = OMAProgress.start(trText(msg), { total: opts.total || 0, current: opts.current || '',
    bytes: !!opts.bytes, onCancel: opts.bytes ? () => invoke('cancel_job') : null });
  try {
    const r = await fn();
    prog.done(typeof opts.doneMsg === 'function' ? opts.doneMsg(r) : (opts.doneMsg || ''));
    return r;
  } catch (e) { prog.error(String(e)); status('오류: ' + e, true); throw e; }
}

// ---------- 설정 / 슬롯 / 북마크 ----------
async function loadSettings() {
  settings = await invoke('get_settings');
  currentLang = settings.language === 'ko' ? 'ko' : 'en';
  if (THEMES.includes(settings.theme)) applyTheme(settings.theme);
  else settings.theme = currentTheme;
  applyLanguage();
}
async function saveSettings() {
  await invoke('save_settings', { settings });
  renderSlots();
  renderBookmarks();
}
function slotKeyLabel(i) { return i < 10 ? 'Ctrl+' + ((i + 1) % 10) : '#' + (i + 1) + ' · ' + t('클릭', 'Click'); }

// 풀기 후 바로 실행할 명령 프리셋 (선택하거나 직접 입력)
const COMMAND_PRESETS = ['./deploy.sh', 'cargo run', 'env -u LD_LIBRARY_PATH -u WEBKIT_EXEC_PATH cargo run', './install-appimage.sh'];
function commandFieldHtml(prefix, current) {
  const cur = (current || '').trim();
  const isPreset = COMMAND_PRESETS.includes(cur);
  const opts = [`<option value="" ${!cur ? 'selected' : ''}>${t('실행 안 함', 'Do not run')}</option>`]
    .concat(COMMAND_PRESETS.map((c) => `<option value="${esc(c)}" ${c === cur ? 'selected' : ''}>${esc(c)}</option>`))
    .concat([`<option value="__custom" ${cur && !isPreset ? 'selected' : ''}>${t('직접 입력…', 'Custom command…')}</option>`])
    .join('');
  return `<div class="row"><select id="${prefix}-cmd-preset">${opts}</select>
    <input type="text" id="${prefix}-cmd" value="${esc(cur)}" placeholder="${t('예: ./deploy.sh', 'e.g. ./deploy.sh')}" spellcheck="false"></div>`;
}
function wireCommandField(m, prefix) {
  const sel = m.querySelector(`#${prefix}-cmd-preset`);
  const inp = m.querySelector(`#${prefix}-cmd`);
  if (!sel || !inp) return;
  sel.onchange = () => {
    if (sel.value === '__custom') { inp.focus(); inp.select(); }
    else inp.value = sel.value;
  };
  inp.oninput = () => {
    const v = inp.value.trim();
    sel.value = !v ? '' : COMMAND_PRESETS.includes(v) ? v : '__custom';
  };
}
function commandFieldValue(m, prefix) {
  return (m.querySelector(`#${prefix}-cmd`)?.value || '').trim();
}

function renderSlots() {
  const box = $('#slots');
  box.innerHTML = '';
  settings.extract_slots.forEach((slot, i) => {
    const b = document.createElement('button');
    b.className = 'slot' + (slot.path ? '' : ' empty');
    b.dataset.slot = i;
    b.title = slot.path
      ? `${slot.path}\n${i < 10 ? t('클릭/', 'Click/') + slotKeyLabel(i) : t('클릭', 'Click')}: ${t('묻지 않고 덮어쓰며 풀기', 'Extract here, overwriting without asking')}${slot.command ? `\n${t('풀기 후 실행', 'Run after extracting')}: ${slot.command}` : ''}\n${t('오른쪽 클릭: 경로·실행 명령 설정', 'Right-click: set path and run command')}`
      : t('클릭해서 풀기 경로 설정', 'Click to set an extract path');
    b.innerHTML = `<span class="n">${slot.command ? '🚀 ' : ''}${esc(slot.label || slot.path || t('비어 있음', 'Empty'))}</span><span class="k">${slotKeyLabel(i)}</span>`;
    b.addEventListener('click', () => {
      if (!slot.path) editSlot(i);
      else extractToSlot(i);
    });
    b.addEventListener('contextmenu', (e) => { e.preventDefault(); editSlot(i); });
    box.appendChild(b);
  });
}

function renderBookmarks() {
  const box = $('#bookmarks');
  box.innerHTML = '';
  settings.bookmarks.forEach((bm, i) => {
    const b = document.createElement('button');
    b.className = 'bookmark';
    b.dataset.bookmark = i;
    b.title = `${bm.path}\n${t('클릭: 이 폴더에 압축 저장', 'Click: save an archive in this folder')}\n${t('파일 끌어다 놓기: 바로 압축', 'Drop files here: compress right away')}\n${t('오른쪽 클릭: 수정/삭제', 'Right-click: edit/delete')}`;
    b.innerHTML = `⭐ ${esc(bm.label || baseName(bm.path))}<span class="p">${esc(bm.path)}</span>`;
    b.addEventListener('click', () => newCompress([], bm.path));
    b.addEventListener('contextmenu', (e) => { e.preventDefault(); editBookmark(i); });
    box.appendChild(b);
  });
}

// ---------- 폴더 이동 기록 (마우스 뒤로/앞으로) ----------
function navigateTo(newCwd) {
  if (!archive || newCwd === cwd) { renderList(); return; }
  navBack.push(cwd);
  navForward = [];
  cwd = newCwd;
  selected.clear();
  renderList();
}
function goBack() {
  if (!archive || !navBack.length) return false;
  navForward.push(cwd);
  cwd = navBack.pop();
  selected.clear();
  $('#search').value = '';
  renderList();
  return true;
}
function goForward() {
  if (!archive || !navForward.length) return false;
  navBack.push(cwd);
  cwd = navForward.pop();
  selected.clear();
  $('#search').value = '';
  renderList();
  return true;
}

// ---------- 압축 열기 / 목록 ----------
// 열면 최상위 첫 폴더(루트 항목)만 보인다. 폴더를 더블클릭하면 그 안으로
// 들어가고, 루트에 파일이 바로 있으면 파일도 함께 보인다.
// [전체 목록]으로 바꾸면 예전처럼 트리 전체가 펼쳐진다.
function folderRows() {
  const map = new Map();
  for (const e of archive.entries) {
    if (!e.name.startsWith(cwd)) continue;
    const rest = e.name.slice(cwd.length);
    if (!rest) continue;
    const slash = rest.indexOf('/');
    if (slash >= 0) {
      const name = rest.slice(0, slash);
      let row = map.get(name);
      if (!row) {
        row = { entry: { name: cwd + name + '/', size: 0, compressed: 0, modified: 0, is_dir: true, method: '' },
          display: name, folder: true, count: 0, depth: 0, hasChildren: false, collapsed: false };
        map.set(name, row);
      }
      if (!e.is_dir) {
        row.entry.size += e.size; row.entry.compressed += e.compressed; row.count++;
      }
      row.entry.modified = Math.max(row.entry.modified, e.modified);
      if (slash < rest.length - 1) row.hasChildren = true;
    } else if (e.is_dir) {
      if (!map.has(rest)) {
        map.set(rest, { entry: { ...e, name: e.name.endsWith('/') ? e.name : e.name + '/' },
          display: rest, folder: true, count: 0, depth: 0, hasChildren: false, collapsed: false });
      }
    } else {
      map.set(rest, { entry: e, display: rest, folder: false, depth: 0 });
    }
  }
  return sortRows([...map.values()]);
}

async function openArchive(path) {
  if (/\.\d{3}$/.test(path)) {
    try {
      const missing = await invoke('missing_parts', { path });
      if (missing.length) {
        showText(t('누락된 분할 조각', 'Missing split parts'), missingPartsGuide(missing));
        status(t('빠진 분할 조각이 있어 열 수 없어요: ', 'Missing split parts: ') + missing.map(baseName).join(', '), true);
        return;
      }
    } catch (e) { /* 확인 실패 시 기존 열기 흐름으로 */ }
  }
  let info;
  try {
    info = await busy('여는 중: ' + baseName(path),
      () => invoke('open_archive', { path, password: settings._password || '' }),
      { current: path, doneMsg: (r) => `${baseName(r.path)} — ${r.entries.filter(e => !e.is_dir).length}` });
  } catch (e) {
    // 헤더까지 암호화된 7z 등은 암호를 먼저 받아야 목록이 열린다.
    if (!String(e).includes('암호')) throw e;
    const pw = await new Promise((resolve) => {
      const m = modal(`<h2>${t('암호 입력', 'Enter password')}</h2>
        <input type="password" id="open-pw" placeholder="암호">
        <div class="buttons"><button class="btn" data-close-modal>취소</button><button class="btn primary" id="open-pw-ok">열기</button></div>`);
      m.querySelector('#open-pw-ok').onclick = () => {
        const v = m.querySelector('#open-pw').value;
        closeModal(m);
        resolve(v);
      };
      m.querySelector('[data-close-modal]').onclick = () => { closeModal(m); resolve(''); };
    });
    if (!pw) throw e;
    settings._password = pw;
    info = await busy('여는 중: ' + baseName(path),
      () => invoke('open_archive', { path, password: pw }),
      { current: path, doneMsg: (r) => `${baseName(r.path)} — ${r.entries.filter(e => !e.is_dir).length}` });
  }
  archive = info;
  // 열면 최상위 첫 폴더만 보이는 폴더 탐색으로 시작한다.
  cwd = '';
  listMode = 'folder';
  navBack = [];
  navForward = [];
  collapsedFolders = new Set();
  selected.clear();
  $('#search').value = '';
  $('#title-path').textContent = info.path;
  document.title = baseName(info.path) + ' — OMA-Zip';
  settings.last_dir = info.path.replace(/\/[^/]*$/, '') || settings.last_dir;
  settings.recent_files = [info.path, ...(settings.recent_files || []).filter((x) => x !== info.path)].slice(0, 20);
  saveSettings();
  renderList();
  status(`${baseName(info.path)} (${info.format}) — 파일 ${info.entries.filter(e => !e.is_dir).length}개`);
}

function currentRows() {
  if (!archive) return [];
  const q = $('#search').value.trim().toLowerCase();
  if (q) {
    // 검색 중에는 전체 경로로 납작하게 보여준다.
    const fileMap = new Map();
    for (const e of archive.entries) {
      if (e.name.toLowerCase().includes(q)) {
        fileMap.set(e.name, { entry: e, display: e.name, folder: e.is_dir, depth: 0 });
      }
    }
    return sortRows([...fileMap.values()]);
  }
  if (listMode === 'folder') return folderRows();
  // 트리 목록: 폴더 줄 아래에 그 안의 폴더/파일이 들여쓰기로
  // 펼쳐져 나온다. 예:
  //   📁 bufflozip (21개)
  //      📁 src (3개)
  //         📄 app.js
  //      📄 README.md
  // 폴더 앞 ▼/▶로 접었다 펼 수 있고, 더블클릭하면 그 폴더
  // 안으로 들어가는 기존 동작도 그대로다.
  const root = { children: new Map() };
  const nodeFor = (parts) => {
    let node = root;
    let path = cwd;
    for (const part of parts) {
      path += part + '/';
      if (!node.children.has(part)) {
        node.children.set(part, {
          name: part, path, folder: true, children: new Map(),
          size: 0, compressed: 0, count: 0, modified: 0,
        });
      }
      node = node.children.get(part);
    }
    return node;
  };
  for (const e of archive.entries) {
    if (!e.name.startsWith(cwd)) continue;
    const rest = e.name.slice(cwd.length);
    if (!rest) continue;
    const parts = rest.replace(/\/$/, '').split('/');
    if (e.is_dir) {
      const node = nodeFor(parts);
      node.modified = Math.max(node.modified, e.modified);
    } else {
      const parent = nodeFor(parts.slice(0, -1));
      parent.children.set(parts[parts.length - 1], {
        name: parts[parts.length - 1], path: e.name, folder: false,
        entry: e, children: null,
      });
      // 조상 폴더들에 크기/개수 집계
      let node = root;
      for (const part of parts.slice(0, -1)) {
        node = node.children.get(part);
        node.size += e.size; node.compressed += e.compressed;
        node.count++; node.modified = Math.max(node.modified, e.modified);
      }
    }
  }
  const rows = [];
  const walk = (node, depth) => {
    for (const child of sortNodes([...node.children.values()])) {
      if (child.folder) {
        const collapsed = collapsedFolders.has(child.path);
        rows.push({
          entry: { name: child.path, size: child.size, compressed: child.compressed, modified: child.modified, is_dir: true, method: '' },
          display: child.name, folder: true, count: child.count,
          depth, hasChildren: child.children.size > 0, collapsed,
        });
        if (!collapsed) walk(child, depth + 1);
      } else {
        rows.push({ entry: child.entry, display: child.name, folder: false, depth });
      }
    }
  };
  walk(root, 0);
  return rows;
}

function rowSortVal(r) {
  const size = r.folder ? r.size : r.entry.size;
  const compressed = r.folder ? r.compressed : r.entry.compressed;
  const modified = r.folder ? r.modified : r.entry.modified;
  switch (sortKey) {
    case 'size': return size;
    case 'compressed': return compressed;
    case 'ratio': return size ? compressed / size : 0;
    case 'modified': return modified;
    case 'kind': return r.folder ? '' : (r.name || r.display).split('.').pop().toLowerCase();
    default: return (r.name || r.display).toLowerCase();
  }
}
function compareRows(a, b) {
  if (a.folder !== b.folder) return a.folder ? -1 : 1;
  const va = rowSortVal(a), vb = rowSortVal(b);
  const c = typeof va === 'string' ? va.localeCompare(vb) : va - vb;
  return sortAsc ? c : -c;
}
function sortRows(rows) { return rows.sort(compareRows); }
function sortNodes(nodes) { return nodes.sort(compareRows); }

function renderList() {
  const tbody = $('#tbody');
  tbody.innerHTML = '';
  $('#empty').style.display = archive ? 'none' : 'block';
  // 브레드크럼
  const bc = $('#breadcrumb');
  if (!archive) { bc.textContent = ''; }
  else {
    const parts = cwd ? cwd.replace(/\/$/, '').split('/') : [];
    let html = `<button data-cwd="">📦 ${esc(baseName(archive.path))}</button>`;
    let acc = '';
    for (const p of parts) {
      acc += p + '/';
      html += ` › <button data-cwd="${esc(acc)}">${esc(p)}</button>`;
    }
    if (cwd) html += ` <button data-cwd="__up">⬆ ${t('위로', 'Up')}</button>`;
    html += ` <button data-listmode="toggle" title="${t('현재 폴더만 보기 / 전체 목록 보기 전환', 'Toggle folder view / full list')}">${listMode === 'folder' ? '📋 ' + t('전체 목록', 'Full list') : '📁 ' + t('폴더 보기', 'Folder view')}</button>`;
    bc.innerHTML = html;
    bc.querySelectorAll('button').forEach((b) => b.addEventListener('click', () => {
      if (b.dataset.listmode) {
        listMode = listMode === 'folder' ? 'all' : 'folder';
        renderList();
        return;
      }
      navigateTo(b.dataset.cwd === '__up' ? cwd.replace(/[^/]+\/$/, '') : b.dataset.cwd);
    }));
  }
  visibleRows = currentRows();
  // 가상 스크롤: 수십만 행이어도 보이는 구간(최대 240행)만 DOM에 만든다
  const wrap = $('#table-wrap');
  const ROW_H = 29;
  let startIdx = 0, endIdx = visibleRows.length;
  if (visibleRows.length > 300 && wrap) {
    startIdx = Math.max(0, Math.floor(wrap.scrollTop / ROW_H) - 40);
    endIdx = Math.min(visibleRows.length, startIdx + 240);
    const topSpacer = document.createElement('tr');
    topSpacer.innerHTML = `<td colspan="7" style="height:${startIdx * ROW_H}px;padding:0;border:0"></td>`;
    tbody.appendChild(topSpacer);
  }
  for (const row of visibleRows.slice(startIdx, endIdx)) {
    const e = row.entry;
    const tr = document.createElement('tr');
    tr.dataset.name = e.name;
    if (selected.has(e.name)) tr.className = 'selected';
    const ratio = e.size ? Math.round((1 - e.compressed / e.size) * 100) + '%' : '';
    tr.innerHTML =
      `<td class="check-col"><input type="checkbox" class="row-check" ${selected.has(e.name) ? 'checked' : ''} title="${t('선택', 'Select')}"></td>` +
      `<td class="name-cell" style="padding-left:${10 + (row.depth || 0) * 20}px">` +
      (row.folder && row.hasChildren && listMode === 'all'
        ? `<span class="tree-toggle" title="${row.collapsed ? t('펼치기', 'Expand') : t('접기', 'Collapse')}">${row.collapsed ? '▶' : '▼'}</span> `
        : `<span class="tree-toggle-spacer"></span> `) +
      `${row.folder ? '📁' : '📄'} ${esc(row.display)}${row.count ? ` <span style="opacity:.6">(${row.count}${t('개', ' items')})</span>` : ''}</td>` +
      `<td class="num">${row.folder && !e.size ? '' : fmtSize(e.size)}</td>` +
      `<td class="num">${e.compressed ? fmtSize(e.compressed) : ''}</td>` +
      `<td class="num">${e.compressed ? ratio : ''}</td>` +
      `<td>${fmtDate(e.modified)}</td>` +
      `<td>${row.folder ? t('폴더', 'Folder') : esc((row.display.split('.').pop() || '').toUpperCase())}</td>`;
    tr.querySelector('.row-check').addEventListener('click', (ev) => {
      ev.stopPropagation();
      // 체크박스: 여러 개 선택 토글 (Shift 누르면 범위)
      // 목록을 다시 그리면 클릭한 체크박스가 사라져 선택이 끊기므로 화면만 맞춘다.
      if (ev.shiftKey && lastClicked) {
        const names = visibleRows.map((r) => r.entry.name);
        const a = names.indexOf(lastClicked), b = names.indexOf(e.name);
        if (a >= 0 && b >= 0) for (let i = Math.min(a, b); i <= Math.max(a, b); i++) selected.add(names[i]);
      } else {
        selected.has(e.name) ? selected.delete(e.name) : selected.add(e.name);
      }
      lastClicked = e.name;
      syncSelectionUI();
    });
    const toggle = tr.querySelector('.tree-toggle');
    if (toggle) {
      toggle.addEventListener('mousedown', (ev) => ev.stopPropagation());
      toggle.addEventListener('click', (ev) => {
        ev.stopPropagation();
        collapsedFolders.has(e.name) ? collapsedFolders.delete(e.name) : collapsedFolders.add(e.name);
        renderList();
      });
    }
    tr.addEventListener('dblclick', () => onRowDblClick(row));
    tr.addEventListener('mousedown', (ev) => onRowMouseDown(ev, row));
    tbody.appendChild(tr);
  }
  if (visibleRows.length > 300 && endIdx < visibleRows.length) {
    const botSpacer = document.createElement('tr');
    botSpacer.innerHTML = `<td colspan="7" style="height:${(visibleRows.length - endIdx) * 29}px;padding:0;border:0"></td>`;
    tbody.appendChild(botSpacer);
  }
  const checkAll = $('#check-all');
  if (checkAll) {
    const selVisible = visibleRows.filter((r) => selected.has(r.entry.name)).length;
    checkAll.checked = visibleRows.length > 0 && selVisible === visibleRows.length;
    checkAll.indeterminate = selVisible > 0 && selVisible < visibleRows.length;
    checkAll.disabled = !visibleRows.length;
  }
  updateStatusRight();
  document.querySelectorAll('#toolbar button[data-act]').forEach((b) => {
    const needs = ['extract', 'add', 'delete', 'test', 'info'].includes(b.dataset.act);
    b.disabled = needs && !archive;
  });
}

// 선택 상태만 화면에 반영한다. 목록을 다시 그리면 mousedown 중인 행이
// 사라져 click/dblclick과 Ctrl·Shift 선택이 끊기므로 선택 변경 때는 이걸 쓴다.
function syncSelectionUI() {
  document.querySelectorAll('#tbody tr').forEach((tr) => {
    const on = selected.has(tr.dataset.name);
    tr.classList.toggle('selected', on);
    const cb = tr.querySelector('.row-check');
    if (cb) cb.checked = on;
  });
  const checkAll = $('#check-all');
  if (checkAll) {
    const selVisible = visibleRows.filter((r) => selected.has(r.entry.name)).length;
    checkAll.checked = visibleRows.length > 0 && selVisible === visibleRows.length;
    checkAll.indeterminate = selVisible > 0 && selVisible < visibleRows.length;
    checkAll.disabled = !visibleRows.length;
  }
  updateStatusRight();
}

function updateStatusRight() {
  if (!archive) { $('#status-right').textContent = ''; return; }
  const files = archive.entries.filter((e) => !e.is_dir);
  let selText = '';
  if (selected.size) {
    const selSize = archive.entries
      .filter((e) => !e.is_dir && [...selected].some((s) => e.name === s || e.name.startsWith(s.endsWith('/') ? s : s + '/')))
      .reduce((a, e) => a + e.size, 0);
    selText = t(`선택 ${selected.size}개 (${fmtSize(selSize)}) · `, `${selected.size} selected (${fmtSize(selSize)}) · `);
  }
  $('#status-right').textContent =
    t(`${selText}파일 ${files.length}개 · 원래 ${fmtSize(archive.total_size)} → 압축 ${fmtSize(archive.total_compressed)}`, `${selText}${files.length} files · original ${fmtSize(archive.total_size)} → compressed ${fmtSize(archive.total_compressed)}`);
}

async function onRowDblClick(row) {
  if (row.folder) {
    $('#search').value = '';
    navigateTo(row.entry.name.endsWith('/') ? row.entry.name : row.entry.name + '/');
  } else if (archive) {
    await busy('여는 중: ' + row.display, () =>
      invoke('open_entry', { archive: archive.path, name: row.entry.name }),
      { total: 1, current: row.entry.name });
    status(row.display + ' 열었어요 (임시 폴더)');
  }
}

// ---------- 풀기 (묻지 않고 덮어쓰기) ----------
function selectedOrNull() {
  return selected.size ? [...selected] : null;
}
async function extractTo(dest, label, slotCommand) {
  if (!archive) { status('먼저 압축 파일을 여세요', true); return; }
  const sel = selectedOrNull();
  let policy = settings.conflict_policy || 'ask';
  if (policy === 'ask') {
    try {
      const conflicts = await invoke('extract_conflicts', { archive: archive.path, selected: sel, dest });
      if (conflicts.length) {
        policy = await conflictDialog(conflicts);
        if (!policy) { status('풀기를 취소했어요'); return; }
      } else policy = 'overwrite';
    } catch (e) { policy = 'overwrite'; }
  }
  const total = sel ? sel.length : archive.entries.filter((e) => !e.is_dir).length;
  const r = await busy(`푸는 중 → ${label || dest}`, () =>
    invoke('extract_to', { archive: archive.path, selected: sel, dest, policy, password: settings._password || '' }),
    { total, bytes: true, current: archive.path, doneMsg: (x) => `${x.files} (${fmtSize(x.bytes)}) → ${x.dest}` });
  status(`풀었어요: 파일 ${r.files}개 (${fmtSize(r.bytes)}) → ${r.dest} (중복은 덮어씀${r.stripped ? ` · ${r.stripped} 폴더 중복 없이 내용만` : ''}${r.threads > 1 ? ` · ${r.threads}코어 병렬` : ''})`);
  // 풀기 성공 후 실행: 경로별 명령이 있으면 그걸, 없으면 전역 deploy 설정
  const cmd = (slotCommand || '').trim();
  if (cmd) {
    status('풀기 후 실행: ' + cmd);
    await runCliCommand(cmd, r.dest);
  } else if (settings.deploy_auto && settings.deploy_command) {
    await runDeploy(r.dest);
  }
  return r;
}
async function extractToSlot(i) {
  const slot = settings.extract_slots[i];
  if (!slot.path) { editSlot(i); return; }
  if (!archive) { status('먼저 압축 파일을 여세요', true); return; }
  await extractTo(slot.path, slot.label || slot.path, slot.command);
}

// ---------- 선택 + 드래그: 슬롯/북마크/창 밖 파일관리자 ----------
// 선택은 mousedown에서 처리한다 (파일관리자 방식).
// 창 밖 드래그: Wayland에서는 이벤트 밖(Tauri 명령)에서 gtk_drag_begin을
// 부르면 컴포지터가 버리므로, Rust 쪽에 드래그를 "예약"해 두면 버튼이
// 눌린 채 누른 지점에서 8px 넘게 움직였을 때 GTK 이벤트 안에서 실제로
// 시작한다. 예약은 mousedown 시점에 미리 걸어 둔다 (작은 파일은 미리
// 풀어 둔 상태라 준비되는 대로 예약). 빠르게 끌어도 창을 벗어난 뒤에야
// 예약되는 일이 없다. 클릭만 하고 놓으면 mouseup에서 예약을 취소한다.
// 큰 파일은 클릭만으로 추출하지 않으려고 끌기 시작할 때 준비+예약한다.
// 창 안에 다시 놓으면 tauri://drag-drop으로 돌아와 슬롯/북마크에 푼다.
let dragState = null;
let nextDragId = 1; // 늦은 disarm이 다음 드래그 예약을 지우지 않게 번호를 붙인다

function onRowMouseDown(ev, row) {
  if (ev.button !== 0 || !archive) return;
  if (ev.target.classList?.contains('row-check')) return; // 체크박스는 click에서 토글
  ev.preventDefault(); // 텍스트 선택/포커스 이동 방지 (dblclick은 그대로 온다)
  $('#table-wrap').focus({ preventScroll: true }); // Ctrl+A가 닿도록
  const name = row.entry.name;
  const baseBefore = new Set(selected);
  // 체크박스 열에서 쓸어내리기 = 마우스로 여러 개/전부 선택 (드래그 꺼내기와 분리)
  if (ev.target.closest?.('td.check-col')) {
    selected.add(name);
    lastClicked = name;
    syncSelectionUI();
    paintState = { mode: 'add', anchor: name, base: baseBefore, lastIndex: visibleRows.findIndex((r) => r.entry.name === name) };
    dragState = null;
    return;
  }
  let canDrag = true;
  let pendingCollapse = null;
  if (ev.shiftKey && lastClicked) {
    const names = visibleRows.map((r) => r.entry.name);
    const a = names.indexOf(lastClicked), b = names.indexOf(name);
    if (a >= 0 && b >= 0) {
      if (!ev.ctrlKey && !ev.metaKey) selected.clear();
      for (let i = Math.min(a, b); i <= Math.max(a, b); i++) selected.add(names[i]);
    }
    canDrag = false; // 범위 선택 중에는 드래그 시작 안 함
  } else if (ev.ctrlKey || ev.metaKey) {
    // 하나씩 쌓기/빼기
    if (selected.has(name)) { selected.delete(name); canDrag = false; }
    else selected.add(name);
    lastClicked = name;
  } else if (!selected.has(name)) {
    selected.clear();
    selected.add(name);
    lastClicked = name;
  } else {
    // 이미 선택된 행: 여러 개 선택을 유지한 채 드래그할 수 있게 두고,
    // 끌지 않고 놓으면 그 행 하나만 선택한 것으로 줄인다.
    pendingCollapse = name;
  }
  syncSelectionUI();
  if (ev.shiftKey || ev.ctrlKey || ev.metaKey) {
    // Shift/Ctrl를 누른 채 쓸어내리면 범위/추가 선택을 이어간다.
    paintState = ev.shiftKey
      ? { mode: 'range', anchor: lastClicked || name, base: (ev.ctrlKey || ev.metaKey) ? baseBefore : new Set(), lastIndex: visibleRows.findIndex((r) => r.entry.name === name) }
      : { mode: selected.has(name) ? 'add' : 'remove', anchor: name, base: baseBefore, lastIndex: visibleRows.findIndex((r) => r.entry.name === name) };
    dragState = null;
    return;
  }
  if (canDrag && selected.size) {
    dragState = {
      x: ev.clientX, y: ev.clientY, lastX: ev.clientX, lastY: ev.clientY,
      active: false, mode: 'pending', // pending -> internal | native-armed
      preparedPaths: null, preparePromise: null,
      armRequested: false, armed: false, nativeFailed: false,
      // Dolphin 직접 추출(DndExtract)용: 누른 시점의 압축/선택을 고정한다.
      archivePath: archive.path, selectedNames: [...selected],
      dragId: nextDragId++,
      pendingCollapse,
    };
    // 작은 파일들은 누르는 즉시 미리 풀고, 준비되는 대로 Rust에 미리
    // 예약까지 걸어 둔다. 실제로 시작할지는 Rust가 누른 지점에서의
    // 이동 거리(8px)로 판단하므로 클릭만 하면 아무 일도 일어나지 않는다.
    // (큰 파일은 끌기 시작할 때 준비+예약한다 — 클릭만으로 큰 추출을 하지 않기 위해)
    const selBytes = archive.entries
      .filter((e) => [...selected].some((n) => e.name === n || e.name.startsWith(n)))
      .reduce((a, e) => a + e.size, 0);
    if (selBytes < 50 * 1024 * 1024) { prepareDragOut(); armNativeDrag(); }
  } else {
    dragState = null;
  }
}

function endDragUI() {
  $('#drag-ghost').hidden = true;
  document.querySelectorAll('.drop-hot').forEach((el) => el.classList.remove('drop-hot'));
}

// 선택 파일을 임시 폴더에 미리 풀어 둔다. 같은 선택은 캐시를 재사용한다.
const dragOutCache = new Map(); // archive경로+선택 -> 임시 파일 경로들
function prepareDragOut() {
  const st = dragState;
  if (!st || st.preparePromise || !archive) return;
  const sel = st.selectedNames || [...selected];
  const arc = st.archivePath || archive.path;
  const key = arc + '\n' + sel.join('\n');
  if (dragOutCache.has(key)) {
    st.preparedPaths = dragOutCache.get(key);
    st.preparePromise = Promise.resolve(st.preparedPaths);
    return;
  }
  st.preparePromise = invoke('prepare_drag_out', { archive: arc, selected: sel })
    .then((paths) => {
      dragOutCache.set(key, paths);
      if (dragOutCache.size > 8) dragOutCache.delete(dragOutCache.keys().next().value);
      st.preparedPaths = paths; // 이 드래그에만 붙인다 (다음 선택에 새지 않게)
      return paths;
    })
    .catch((e) => { status('드래그 준비 오류: ' + e, true); return null; });
}

// 네이티브(GTK) 드래그를 Rust에 예약한다. 누른 지점에서 8px 넘게
// 움직이면 GTK 이벤트 안에서 시작돼 Dolphin·바탕화면이 받는다 (Wayland 포함).
// mousedown 시점에 미리 예약하고(작은 파일), 큰 파일은 끌기 시작할 때
// 준비가 끝나는 대로 예약한다. 실패하면 창 안 드래그로 이어간다.
async function armNativeDrag() {
  if (!dragState || dragState.armRequested || dragState.nativeFailed) return;
  dragState.armRequested = true;
  const st = dragState;
  prepareDragOut();
  const paths = st.preparedPaths || (st.preparePromise && await st.preparePromise);
  if (dragState !== st) return; // 이미 놓았음 — 예약한 적 없으니 취소도 불필요
  if (!paths || !paths.length) {
    st.armRequested = false;
    if (st.active) st.mode = 'internal';
    return;
  }
  try {
    await invoke('arm_drag_out', {
      paths, archive: st.archivePath, selected: st.selectedNames,
      pressX: st.x, pressY: st.y, dragId: st.dragId,
    });
    if (dragState !== st) {
      // 예약이 도착하기 전에 놓았음: 번호가 맞는 예약만 취소한다.
      invoke('disarm_drag_out', { dragId: st.dragId }).catch(() => {});
      return;
    }
    st.armed = true;
    if (st.active) {
      // 이미 끌고 있는 중(큰 파일 등)에 예약이 걸린 경우에만 화면을 바꾼다.
      // mousedown 직후 미리 예약된 경우는 조용히 두고, 실제로 시작되면
      // drag-out-started 이벤트가 상태바에 알린다.
      st.mode = 'native-armed';
      endDragUI();
      status('끌어내는 중… 탐색기·바탕화면에 놓으면 묻지 않고 바로 풀립니다');
    }
  } catch (e) {
    // 임시 파일이 정리됐을 수 있으니 캐시를 비우고 창 안 드래그로 유지
    dragOutCache.clear();
    status('드래그 꺼내기 실패: ' + e + ' (경로 버튼에 놓으면 바로 풀립니다)', true);
    if (dragState === st) {
      st.armed = false;
      st.armRequested = false;
      st.nativeFailed = true;
      if (st.active) st.mode = 'internal';
    }
  }
}

function disarmNativeDrag(st) {
  if (st) invoke('disarm_drag_out', { dragId: st.dragId }).catch(() => {});
}

// ---------- 마우스 범위 선택 (빈 곳 끌기 / 쓸어내리기) ----------
let paintState = null; // 체크박스 열·Ctrl·Shift 쓸어내리기
let bandState = null;  // 빈 곳에서 끌어 범위 선택

function rowIndexAtPoint(x, y) {
  const tr = document.elementFromPoint(x, y)?.closest?.('#tbody tr');
  if (!tr) return -1;
  return visibleRows.findIndex((r) => r.entry.name === tr.dataset.name);
}
function applyPaint(ev) {
  const idx = rowIndexAtPoint(ev.clientX, ev.clientY);
  if (idx < 0) return;
  const names = visibleRows.map((r) => r.entry.name);
  if (paintState.mode === 'range') {
    const a = names.indexOf(paintState.anchor);
    if (a < 0) return;
    selected = new Set(paintState.base);
    for (let i = Math.min(a, idx); i <= Math.max(a, idx); i++) selected.add(names[i]);
  } else {
    const from = paintState.lastIndex >= 0 ? paintState.lastIndex : idx;
    for (let i = Math.min(from, idx); i <= Math.max(from, idx); i++) {
      if (paintState.mode === 'add') selected.add(names[i]);
      else selected.delete(names[i]);
    }
  }
  paintState.lastIndex = idx;
  syncSelectionUI();
}
function applyBand(ev) {
  const x1 = Math.min(bandState.x, ev.clientX), x2 = Math.max(bandState.x, ev.clientX);
  const y1 = Math.min(bandState.y, ev.clientY), y2 = Math.max(bandState.y, ev.clientY);
  const band = $('#select-band');
  band.hidden = false;
  band.style.left = x1 + 'px';
  band.style.top = y1 + 'px';
  band.style.width = (x2 - x1) + 'px';
  band.style.height = (y2 - y1) + 'px';
  selected = new Set(bandState.base);
  document.querySelectorAll('#tbody tr').forEach((tr) => {
    const r = tr.getBoundingClientRect();
    if (r.bottom >= y1 && r.top <= y2 && r.right >= x1 && r.left <= x2) {
      selected.add(tr.dataset.name);
    }
  });
  syncSelectionUI();
}
// 빈 곳(행 아래 여백 등)에서 끌면 범위 선택. 행에서 끌면 기존 드래그 꺼내기.
$('#table-wrap').addEventListener('mousedown', (ev) => {
  if (ev.button !== 0 || !archive) return;
  if (ev.target.closest('tr, th, input, button')) return;
  ev.preventDefault();
  $('#table-wrap').focus({ preventScroll: true });
  bandState = {
    x: ev.clientX, y: ev.clientY,
    base: (ev.ctrlKey || ev.metaKey || ev.shiftKey) ? new Set(selected) : new Set(),
    moved: false,
  };
  dragState = null;
});

document.addEventListener('mousemove', (ev) => {
  if (paintState) {
    if ((ev.buttons & 1) === 0) { paintState = null; return; }
    applyPaint(ev);
    return;
  }
  if (bandState) {
    if ((ev.buttons & 1) === 0) { bandState = null; $('#select-band').hidden = true; return; }
    if (Math.hypot(ev.clientX - bandState.x, ev.clientY - bandState.y) > 4) bandState.moved = true;
    if (bandState.moved) applyBand(ev);
    return;
  }
  if (!dragState) return;
  if ((ev.buttons & 1) === 0) { // 창 밖에서 놓쳐 mouseup을 못 받은 경우
    disarmNativeDrag(dragState); // 미리 걸어 둔 예약도 같이 취소
    dragState = null;
    endDragUI();
    return;
  }
  dragState.lastX = ev.clientX;
  dragState.lastY = ev.clientY;
  const dx = ev.clientX - dragState.x, dy = ev.clientY - dragState.y;
  if (!dragState.active && Math.hypot(dx, dy) > 8) {
    dragState.active = true;
    dragState.mode = 'internal';
    dragState.pendingCollapse = null;
    prepareDragOut();
    armNativeDrag();
    const ghost = $('#drag-ghost');
    ghost.textContent = trText(`📄 ${selected.size}개 — 경로 버튼/북마크에 놓으면 바로 풀기, 창 밖으로 끌면 파일관리자로 꺼내기`);
    ghost.hidden = false;
  }
  if (!dragState.active || dragState.mode !== 'internal') return;
  const ghost = $('#drag-ghost');
  ghost.style.left = (ev.clientX + 14) + 'px';
  ghost.style.top = (ev.clientY + 14) + 'px';
  document.querySelectorAll('.slot,.bookmark').forEach((el) => {
    const r = el.getBoundingClientRect();
    el.classList.toggle('drop-hot',
      ev.clientX >= r.left && ev.clientX <= r.right && ev.clientY >= r.top && ev.clientY <= r.bottom);
  });
});

document.addEventListener('mouseup', async (ev) => {
  if (paintState) {
    paintState = null;
    if (selected.size) status(`선택 ${selected.size}개`);
    return;
  }
  if (bandState) {
    const wasMoved = bandState.moved;
    bandState = null;
    $('#select-band').hidden = true;
    if (!wasMoved) {
      // 빈 곳 클릭: 선택 해제
      selected.clear();
      syncSelectionUI();
    } else if (selected.size) {
      status(`선택 ${selected.size}개`);
    }
    return;
  }
  if (!dragState) return;
  const st = dragState;
  dragState = null;
  endDragUI();
  // mousedown 때 미리 걸어 둔 예약 취소. 네이티브 드래그가 이미 시작됐으면
  // 예약은 소진된 뒤라 무해하고, 번호가 달라 다음 드래그 예약은 안 지운다.
  disarmNativeDrag(st);
  if (!archive) return;
  if (!st.active) {
    // 끌지 않고 놓음: 여러 개 선택 중 하나를 눌렀으면 그 하나만 선택
    if (st.pendingCollapse) {
      selected.clear();
      selected.add(st.pendingCollapse);
      lastClicked = st.pendingCollapse;
      syncSelectionUI();
    }
    return;
  }
  if (st.mode === 'native-armed') {
    // 네이티브 드래그가 처리 중: 창 안에 놓으면 tauri://drag-drop으로
    // 돌아와 슬롯/북마크 처리를 하므로 여기서 또 풀지 않는다.
    return;
  }
  const slotEl = document.elementFromPoint(ev.clientX, ev.clientY)?.closest('.slot');
  if (slotEl) { await extractToSlot(Number(slotEl.dataset.slot)); return; }
  const bmEl = document.elementFromPoint(ev.clientX, ev.clientY)?.closest('.bookmark');
  if (bmEl) {
    const bm = settings.bookmarks[Number(bmEl.dataset.bookmark)];
    await extractTo(bm.path, bm.label || bm.path);
  }
});

// 빠르게 끌어서 가장자리 이벤트를 건너뛰고 바로 나간 경우
document.addEventListener('mouseout', (ev) => {
  if (ev.relatedTarget) return; // 창 안 이동
  if (dragState && dragState.active && dragState.mode === 'internal' && !dragState.nativeFailed && archive) {
    armNativeDrag();
  }
});

// ---------- 창에 파일 끌어다 놓기 (Tauri 네이티브 드롭) ----------
async function setupDrop() {
  await listen('tauri://drag-drop', async (event) => {
    const paths = event.payload.paths || [];
    const pos = event.payload.position || { x: 0, y: 0 };
    if (!paths.length) return;
    const dpr = window.devicePixelRatio || 1;
    const el = document.elementFromPoint(pos.x / dpr, pos.y / dpr);
    const bmEl = el?.closest('.bookmark');
    const slotEl = el?.closest('.slot');
    // 우리 창에서 끌어낸 임시 파일이 다시 창 안에 놓인 경우:
    // 새로 열거나 압축하지 말고 슬롯/북마크에 바로 풀기로 처리한다.
    const ownDrag = paths.every((p) => p.includes('bufflozip-drag-'));
    if (ownDrag && archive) {
      if (slotEl) await extractToSlot(Number(slotEl.dataset.slot));
      else if (bmEl) {
        const bm = settings.bookmarks[Number(bmEl.dataset.bookmark)];
        await extractTo(bm.path, bm.label || bm.path);
      }
      return;
    }
    if (bmEl) {
      // 북마크에 놓으면 바로 압축 저장
      const bm = settings.bookmarks[Number(bmEl.dataset.bookmark)];
      await compressToBookmark(paths, bm);
      return;
    }
    if (slotEl && archive) {
      await extractToSlot(Number(slotEl.dataset.slot));
      return;
    }
    if (paths.length === 1 && ARCHIVE_RE.test(paths[0])) {
      await openArchive(paths[0]);
    } else if (archive && paths.every((p) => !ARCHIVE_RE.test(p))) {
      // 열린 압축에 추가할지, 새 압축 만들지 물어보기 대신 새 압축 창 (추가 버튼도 있음)
      newCompress(paths, '');
    } else {
      newCompress(paths, '');
    }
  });
}

async function compressToBookmark(paths, bm) {
  const first = baseName(paths[0]).replace(/\.[^.]+$/, '');
  const fmt = settings.default_format || 'tar.zst';
  const name = (paths.length === 1 ? first : first + t(' 외 ' + (paths.length - 1) + '개', ' and ' + (paths.length - 1) + ' more')) + '.' + fmt;
  const dest = bm.path.replace(/\/$/, '') + '/' + name;
  const options = fmt === 'tar.zst' ? compressOptions() : { split_bytes: 0, level: 3, skip_compressed: false };
  const r = await busy('압축 중 → ' + dest, () => invoke('create_archive', { dest, inputs: paths, options }),
    { total: paths.length, bytes: true, current: paths.join('\n'), doneMsg: (x) => `${x.files} → ${x.dest}` });
  status(`압축했어요: 파일 ${r.files}개 → ${r.dest} (중복은 덮어씀${r.threads > 1 ? ` · ${r.threads}코어 병렬` : ''})`);
}

// ---------- 모달 공통 ----------
function modal(html) {
  const root = $('#modal-root');
  // 설정 창 위에 폴더 선택 창이 겹쳐 뜨므로, 기존 창을 지우지 않고 쌓는다.
  // 예전에는 innerHTML로 교체해서 찾아보기로 폴더를 고르면 원래 설정 창이
  // 사라지고, 고른 경로가 분리된 입력칸에만 들어가 등록이 안 됐다.
  const back = document.createElement('div');
  back.className = 'modal-back';
  back.innerHTML = `<div class="modal">${html}</div>`;
  root.appendChild(back);
  back.querySelectorAll('[data-close-modal]').forEach((b) => b.addEventListener('click', () => closeModal(back)));
  applyI18n(back);
  back.addEventListener('mousedown', (e) => { if (e.button === 0 && e.target === back) closeModal(back); });
  return back.querySelector('.modal');
}
function closeModal(el) {
  const root = $('#modal-root');
  const back = el instanceof Element ? (el.classList.contains('modal-back') ? el : el.closest('.modal-back')) : root.lastElementChild;
  if (back) back.remove();
}

// 폴더/파일 선택 창. mode: 'dir' | 'archive' | 'files'
function pickPath(mode, startDir) {
  return new Promise((resolve) => {
    let cur = startDir || settings.last_dir;
    let picked = new Set();
    const m = modal(`
      <h2>${mode === 'dir' ? '폴더 선택' : mode === 'archive' ? '압축 파일 열기' : '파일/폴더 선택'}</h2>
      <div class="row"><input type="text" id="pick-path"><button class="btn" id="pick-up">⬆ 위로</button></div>
      <div class="row" id="pick-mkdir-row" style="display:none;margin-top:8px">
        <input type="text" id="pick-mkdir-name" placeholder="${t('새 폴더 이름', 'New folder name')}">
        <button class="btn primary" id="pick-mkdir-ok">${t('만들기', 'Create')}</button>
      </div>
      <div class="picker-list" id="pick-list" style="margin-top:8px"></div>
      <div class="buttons">
        ${mode === 'dir' ? '<button class="btn" id="pick-mkdir">새 폴더</button>' : ''}
        <button class="btn" id="pick-cancel">취소</button>
        <button class="btn primary" id="pick-ok">선택</button>
      </div>`);
    const pathInput = m.querySelector('#pick-path');
    async function load(dir) {
      try {
        const listing = await invoke('list_dir', { path: dir });
        cur = listing.path;
        pathInput.value = cur;
        picked.clear();
        const list = m.querySelector('#pick-list');
        list.innerHTML = '';
        for (const e of listing.entries) {
          if (mode === 'archive' && !e.is_dir && !e.is_archive) continue;
          const div = document.createElement('div');
          div.className = 'item';
          div.innerHTML = `<span>${e.is_dir ? '📁' : e.is_archive ? '📦' : '📄'}</span><span>${esc(e.name)}</span>` +
            (e.is_dir ? '' : `<span style="margin-left:auto;opacity:.6">${fmtSize(e.size)}</span>`);
          div.addEventListener('click', (ev) => {
            if (mode === 'files' && (ev.ctrlKey || ev.metaKey)) {
              picked.has(e.path) ? picked.delete(e.path) : picked.add(e.path);
              div.classList.toggle('picked');
            } else {
              picked.clear();
              list.querySelectorAll('.picked').forEach((x) => x.classList.remove('picked'));
              picked.add(e.path);
              div.classList.add('picked');
              pathInput.value = e.path;
            }
          });
          div.addEventListener('dblclick', () => {
            if (e.is_dir) load(e.path);
            else finish([e.path]);
          });
          list.appendChild(div);
        }
        m.querySelector('#pick-up').onclick = () => { if (listing.parent) load(listing.parent); };
      } catch (err) { status('오류: ' + err, true); }
    }
    function finish(val) { closeModal(m); resolve(val); }
    m.querySelector('#pick-cancel').onclick = () => finish(null);
    m.querySelector('#pick-ok').onclick = () => {
      if (mode === 'dir') {
        const typed = pathInput.value.trim();
        // 직접 입력한 새 폴더 경로도 그대로 지정할 수 있게 한다.
        if (typed && typed !== cur) finish([typed]);
        else finish([picked.size ? [...picked][0] : (typed || cur)]);
      }
      else if (picked.size) finish([...picked]);
      else if (pathInput.value) finish([pathInput.value]);
      else finish(null);
    };
    const mkdirBtn = m.querySelector('#pick-mkdir');
    if (mkdirBtn) {
      const row = m.querySelector('#pick-mkdir-row');
      const nameInput = m.querySelector('#pick-mkdir-name');
      mkdirBtn.onclick = () => { row.style.display = 'flex'; nameInput.focus(); };
      const createFolder = async () => {
        const name = nameInput.value.trim();
        if (!name) { status(t('새 폴더 이름을 입력하세요', 'Enter a new folder name'), true); nameInput.focus(); return; }
        if (/[\\/]/.test(name)) { status(t('폴더 이름에 / 를 넣을 수 없어요', 'Folder name cannot contain /'), true); return; }
        const target = cur.replace(/\/$/, '') + '/' + name;
        try {
          await invoke('make_dir', { path: target });
          row.style.display = 'none';
          nameInput.value = '';
          // 만든 폴더 안으로 바로 들어가서, 그대로 선택하면 그 폴더가 지정된다.
          await load(target);
          picked.clear(); picked.add(target); pathInput.value = target;
          status(t('새 폴더를 만들었어요: ', 'Created folder: ') + target);
        } catch (err) { status(t('새 폴더 만들기 실패: ', 'Could not create folder: ') + err, true); }
      };
      m.querySelector('#pick-mkdir-ok').onclick = createFolder;
      nameInput.addEventListener('keydown', (e) => { if (e.key === 'Enter') createFolder(); });
    }
    pathInput.addEventListener('keydown', (e) => { if (e.key === 'Enter') load(pathInput.value); });
    load(cur);
  });
}

// Dolphin 메뉴에서 형식이 정해져 오면 묻지 않고 바로 압축한다.
// 저장 위치는 선택한 항목이 있는 폴더, 이름은 첫 항목(폴더) 이름.
// 같은 이름이 있으면 덮어쓰지 않고 (1), (2)를 붙인다.
async function autoCompress(inputs, format) {
  const first = inputs[0].replace(/\/+$/, '');
  const parent = first.includes('/') ? first.slice(0, first.lastIndexOf('/')) || '/' : '.';
  const base = baseName(first).replace(/\.[^.]+$/, '') || 'archive';
  let existing = new Set();
  try {
    const listing = await invoke('list_dir', { path: parent });
    existing = new Set((listing.entries || []).map((e) => e.name));
  } catch (e) { /* 목록을 못 읽으면 기본 이름으로 진행 */ }
  let name = `${base}.${format}`;
  for (let i = 1; existing.has(name) || existing.has(`${name}.001`); i++) {
    name = `${base} (${i}).${format}`;
  }
  const dest = (parent === '/' ? '' : parent) + '/' + name;
  const options = compressOptions();
  if (format !== 'tar.zst') options.split_bytes = 0;
  options.password = '';
  const r = await busy('압축 중 → ' + dest, () => invoke('create_archive', { dest, inputs, options }),
    { total: inputs.length, bytes: true, current: inputs.join('\n'), doneMsg: (x) => `${x.files} (${fmtSize(x.bytes)}) → ${x.dest}` });
  status(`압축했어요: 파일 ${r.files}개 (${fmtSize(r.bytes)}) → ${r.dest}${r.threads > 1 ? ` · ${r.threads}코어 병렬` : ''}`);
  if (options.split_bytes > 0) await showSplitDone(r.dest, settings.split_gb);
  await openArchive(r.dest);
}

// ---------- 새 압축 만들기 ----------
async function newCompress(inputs, destDir) {
  inputs = [...inputs];
  const formats = ['tar.zst', 'zip', '7z', 'tar.gz', 'tar.xz', 'tar.bz2', 'tar'];
  const bookmarkOpts = settings.bookmarks
    .map((b, i) => `<option value="${esc(b.path)}" ${b.path === destDir ? 'selected' : ''}>⭐ ${esc(b.label || baseName(b.path))} (${esc(b.path)})</option>`)
    .join('');
  const defaultName = inputs.length
    ? baseName(inputs[0]).replace(/\.[^.]+$/, '') + (inputs.length > 1 ? t(' 외 ' + (inputs.length - 1) + '개', ' and ' + (inputs.length - 1) + ' more') : '')
    : t('새 압축', 'New archive');
  const m = modal(`
    <h2>새 압축 만들기</h2>
    <label>압축할 파일/폴더</label>
    <div class="input-list" id="nc-inputs"></div>
    <div class="row" style="margin-top:6px"><button class="btn" id="nc-add">＋ 파일/폴더 추가</button></div>
    <label>저장할 곳 (북마크)</label>
    <select id="nc-dest">${bookmarkOpts}<option value="__custom">직접 지정…</option></select>
    <div class="row" id="nc-custom-row" style="display:none;margin-top:6px">
      <input type="text" id="nc-custom" placeholder="/home/.../폴더">
      <button class="btn" id="nc-browse">찾아보기</button>
    </div>
    <label>파일 이름 · 형식</label>
    <div class="row">
      <input type="text" id="nc-name" value="${esc(defaultName)}">
      <select id="nc-format" style="flex:0 0 130px">${formats.map((f) => `<option value=".${f}" ${f === (settings.default_format || 'tar.zst') ? 'selected' : ''}>.${f}</option>`).join('')}</select>
    </div>
    ${optionsHtml('nc')}
    <div class="buttons">
      <button class="btn" id="nc-cancel">취소</button>
      <button class="btn primary" id="nc-ok">압축하기</button>
    </div>`);
  function renderInputs() {
    const box = m.querySelector('#nc-inputs');
    box.innerHTML = inputs.length ? '' : '<div class="item" style="opacity:.6">아직 없어요. 추가 버튼을 누르거나 창에 파일을 끌어다 놓으세요.</div>';
    inputs.forEach((p, i) => {
      const div = document.createElement('div');
      div.className = 'item';
      div.innerHTML = `<span>${esc(p)}</span><button title="빼기">✕</button>`;
      div.querySelector('button').onclick = () => { inputs.splice(i, 1); renderInputs(); };
      box.appendChild(div);
    });
  }
  renderInputs();
  wireSplitGuide(m, 'nc');
  m.querySelector('#nc-add').onclick = async () => {
    const picked = await pickPath('files', settings.last_dir);
    if (picked) { inputs.push(...picked); renderInputs(); }
  };
  const destSel = m.querySelector('#nc-dest');
  if (destDir && !settings.bookmarks.some((b) => b.path === destDir)) {
    destSel.value = '__custom';
    m.querySelector('#nc-custom-row').style.display = 'flex';
    m.querySelector('#nc-custom').value = destDir;
  }
  destSel.onchange = () => {
    m.querySelector('#nc-custom-row').style.display = destSel.value === '__custom' ? 'flex' : 'none';
  };
  m.querySelector('#nc-browse').onclick = async () => {
    const picked = await pickPath('dir', m.querySelector('#nc-custom').value.trim() || settings.last_dir);
    if (picked) {
      destSel.value = '__custom';
      m.querySelector('#nc-custom-row').style.display = 'flex';
      m.querySelector('#nc-custom').value = picked[0];
    }
  };
  m.querySelector('#nc-cancel').onclick = closeModal;
  m.querySelector('#nc-ok').onclick = async () => {
    if (!inputs.length) { status('압축할 파일을 먼저 추가하세요', true); return; }
    const dir = destSel.value === '__custom' ? m.querySelector('#nc-custom').value.trim() : destSel.value;
    const name = m.querySelector('#nc-name').value.trim();
    const fmt = m.querySelector('#nc-format').value;
    if (!dir || !name) { status('저장할 곳과 파일 이름을 입력하세요', true); return; }
    const dest = dir.replace(/\/$/, '') + '/' + name.replace(/\.(zip|tar\.gz|tar\.xz|tar\.zst|tar\.bz2|tar)(\.\d{3})?$/i, '') + fmt;
    const options = readOptions(m, 'nc'); if (fmt !== '.tar.zst') options.split_bytes = 0;
    settings.default_format = fmt.slice(1); await saveSettings();
    closeModal();
    const r = await busy('압축 중 → ' + dest, () => invoke('create_archive', { dest, inputs, options }),
      { total: inputs.length, bytes: true, current: inputs.join('\n'), doneMsg: (x) => `${x.files} (${fmtSize(x.bytes)}) → ${x.dest}` });
    status(`압축했어요: 파일 ${r.files}개 (${fmtSize(r.bytes)}) → ${r.dest}${r.threads > 1 ? ` · ${r.threads}코어 병렬` : ''}`);
    await openArchive(r.dest);
  };
}

// ---------- 풀기 창 ----------
async function extractDialog() {
  if (!archive) { status('먼저 압축 파일을 여세요', true); return; }
  const slotOpts = settings.extract_slots
    .map((s, i) => s.path ? `<option value="${esc(s.path)}">${i + 1}. ${esc(s.label || baseName(s.path))} (${esc(s.path)})</option>` : '')
    .join('');
  const bmOpts = settings.bookmarks
    .map((b) => `<option value="${esc(b.path)}">⭐ ${esc(b.label || baseName(b.path))} (${esc(b.path)})</option>`)
    .join('');
  const m = modal(`
    <h2>압축 풀기</h2>
    <p>${selected.size ? t(`선택한 <b>${selected.size}개</b>를 풉니다.`, `<b>${selected.size} selected items</b> will be extracted.`) : t('전체 파일을 풉니다.', 'All files will be extracted.')}
       같은 이름이 있으면 <b>묻지 않고 덮어씁니다.</b></p>
    <label>풀 폴더</label>
    <select id="ex-dest">${slotOpts}${bmOpts}<option value="__custom">직접 지정…</option></select>
    <div class="row" id="ex-custom-row" style="display:none;margin-top:6px">
      <input type="text" id="ex-custom" placeholder="/home/.../폴더">
      <button class="btn" id="ex-browse">찾아보기</button>
    </div>
    <div class="buttons">
      <button class="btn" id="ex-cancel">취소</button>
      <button class="btn primary" id="ex-ok">풀기</button>
    </div>`);
  const sel = m.querySelector('#ex-dest');
  sel.onchange = () => { m.querySelector('#ex-custom-row').style.display = sel.value === '__custom' ? 'flex' : 'none'; };
  m.querySelector('#ex-browse').onclick = async () => {
    const picked = await pickPath('dir', settings.last_dir);
    if (picked) { closeModal(); await extractTo(picked[0]); }
  };
  m.querySelector('#ex-cancel').onclick = closeModal;
  m.querySelector('#ex-ok').onclick = async () => {
    const dest = sel.value === '__custom' ? m.querySelector('#ex-custom').value.trim() : sel.value;
    if (!dest) { status('풀 폴더를 입력하세요', true); return; }
    closeModal();
    await extractTo(dest);
  };
}

// ---------- 슬롯/북마크 설정 ----------
async function editSlot(i) {
  const slot = settings.extract_slots[i];
  const m = modal(`
    <h2>풀기 경로 ${i + 1} 설정 (${slotKeyLabel(i)})</h2>
    <label>이름</label><input type="text" id="sl-label" value="${esc(slot.label)}" placeholder="예: 다운로드">
    <label>폴더 경로 (직접 입력하거나 찾아보기)</label>
    <div class="row"><input type="text" id="sl-path" value="${esc(slot.path)}" placeholder="~/Downloads">
    <button class="btn" id="sl-browse">찾아보기</button></div>
    <label>풀기 후 바로 실행 (선택하거나 직접 입력, 비우면 실행 안 함)</label>
    ${commandFieldHtml('sl', slot.command)}
    <p class="dim">이 경로로 풀기가 끝나면 위 명령을 푼 폴더에서 하단 CLI 창으로 바로 실행합니다.
    예: deploy.sh로 업로드/배포, cargo run</p>
    <div class="buttons">
      <button class="btn" id="sl-clear">비우기</button>
      <button class="btn" id="sl-cancel">취소</button>
      <button class="btn primary" id="sl-ok">저장</button>
    </div>`);
  wireCommandField(m, 'sl');
  m.querySelector('#sl-browse').onclick = async () => {
    const picked = await pickPath('dir', m.querySelector('#sl-path').value.trim() || slot.path || settings.last_dir);
    if (picked) {
      // 바로 저장하지 않고 입력칸만 채운다. 실행 명령까지 고른 뒤 한 번에 저장.
      m.querySelector('#sl-path').value = picked[0];
      if (!m.querySelector('#sl-label').value.trim()) {
        m.querySelector('#sl-label').value = baseName(picked[0]);
      }
    }
  };
  m.querySelector('#sl-clear').onclick = async () => {
    settings.extract_slots[i] = { label: '', path: '', command: '' };
    await saveSettings(); closeModal();
  };
  m.querySelector('#sl-cancel').onclick = closeModal;
  m.querySelector('#sl-ok').onclick = async () => {
    const path = m.querySelector('#sl-path').value.trim();
    if (!path) { status(t('폴더 경로를 입력하거나 찾아보기로 지정하세요', 'Enter a folder path or browse to choose one'), true); m.querySelector('#sl-path').focus(); return; }
    const command = commandFieldValue(m, 'sl');
    try {
      // 아직 없는 새 폴더 경로를 입력해도 만들어서 등록한다.
      await invoke('make_dir', { path });
      settings.extract_slots[i] = {
        label: m.querySelector('#sl-label').value.trim() || baseName(path),
        path,
        command,
      };
      await saveSettings();
    } catch (err) { status(t('풀기 경로 저장 실패: ', 'Could not save extract path: ') + err, true); return; }
    closeModal(m);
    status(`풀기 경로 ${i + 1} 저장했어요${command ? ` · 풀기 후 실행: ${command}` : ''}`);
  };
}

async function slotsDialog() {
  const rows = settings.extract_slots.map((s, i) => `
    <div class="slot-edit-row">
      <span class="k">${i + 1} · ${slotKeyLabel(i)}</span>
      <input type="text" class="label" data-i="${i}" data-f="label" value="${esc(s.label)}" placeholder="이름">
      <input type="text" data-i="${i}" data-f="path" value="${esc(s.path)}" placeholder="~/폴더">
      <input type="text" data-i="${i}" data-f="command" list="cmd-presets" value="${esc(s.command || '')}" placeholder="풀기 후 실행 (선택/입력)" spellcheck="false">
    </div>`).join('');
  const m = modal(`
    <h2>풀기 경로 10개 설정</h2>
    <p>버튼을 클릭하면 그 폴더에 묻지 않고 덮어쓰며 풉니다. 단축키는 Ctrl+1~0입니다.
    실행 명령을 적어 두면 풀기가 끝난 뒤 그 명령까지 한 번에 실행합니다.</p>
    <datalist id="cmd-presets">${COMMAND_PRESETS.map((c) => `<option value="${esc(c)}">`).join('')}</datalist>
    ${rows}
    <div class="buttons">
      <button class="btn" id="sd-cancel">취소</button>
      <button class="btn primary" id="sd-ok">저장</button>
    </div>`);
  m.querySelector('#sd-cancel').onclick = closeModal;
  m.querySelector('#sd-ok').onclick = async () => {
    const next = settings.extract_slots.map((slot) => ({ ...slot }));
    m.querySelectorAll('input[data-i]').forEach((inp) => {
      next[Number(inp.dataset.i)][inp.dataset.f] = inp.value.trim();
    });
    try {
      for (const slot of next) {
        if (slot.path) {
          await invoke('make_dir', { path: slot.path });
          if (!slot.label) slot.label = baseName(slot.path);
        }
      }
      settings.extract_slots = next;
      await saveSettings();
    } catch (err) { status(t('풀기 경로 저장 실패: ', 'Could not save extract paths: ') + err, true); return; }
    closeModal(m);
    status('풀기 경로 저장했어요');
  };
}

async function editBookmark(i) {
  const isNew = i < 0;
  const bm = isNew ? { label: '', path: '' } : settings.bookmarks[i];
  const m = modal(`
    <h2>${isNew ? '북마크 추가' : '북마크 수정'} (압축 저장)</h2>
    <label>이름</label><input type="text" id="bm-label" value="${esc(bm.label)}">
    <label>폴더 경로</label>
    <div class="row"><input type="text" id="bm-path" value="${esc(bm.path)}" placeholder="~/Downloads">
    <button class="btn" id="bm-browse">찾아보기</button></div>
    <div class="buttons">
      ${isNew ? '' : '<button class="btn" id="bm-delete">삭제</button>'}
      <button class="btn" id="bm-cancel">취소</button>
      <button class="btn primary" id="bm-ok">저장</button>
    </div>`);
  m.querySelector('#bm-browse').onclick = async () => {
    const picked = await pickPath('dir', m.querySelector('#bm-path').value.trim() || bm.path || settings.last_dir);
    if (picked) {
      m.querySelector('#bm-path').value = picked[0];
      if (!m.querySelector('#bm-label').value.trim()) m.querySelector('#bm-label').value = baseName(picked[0]);
    }
  };
  const del = m.querySelector('#bm-delete');
  if (del) del.onclick = async () => {
    settings.bookmarks.splice(i, 1);
    await saveSettings(); closeModal();
  };
  m.querySelector('#bm-cancel').onclick = closeModal;
  m.querySelector('#bm-ok').onclick = async () => {
    const path = m.querySelector('#bm-path').value.trim();
    if (!path) { status('폴더 경로를 입력하세요', true); return; }
    const item = { label: m.querySelector('#bm-label').value.trim() || baseName(path), path };
    try {
      await invoke('make_dir', { path });
      if (isNew) settings.bookmarks.push(item); else settings.bookmarks[i] = item;
      await saveSettings();
    } catch (err) { status(t('북마크 저장 실패: ', 'Could not save bookmark: ') + err, true); return; }
    closeModal(m);
    status('북마크 저장했어요');
  };
}

// ---------- 동작 ----------
const actions = {
  async new() { newCompress([], ''); },
  async open() {
    const picked = await pickPath('archive', settings.last_dir);
    if (picked) await openArchive(picked[0]);
  },
  async extract() { extractDialog(); },
  async add() {
    if (!archive) { status('먼저 압축 파일을 여세요', true); return; }
    const picked = await pickPath('files', settings.last_dir);
    if (!picked) return;
    archive = await busy('추가 중', () => invoke('add_files', { archive: archive.path, inputs: picked }),
      { total: picked.length, current: picked.join('\n') });
    renderList();
    status(`추가했어요: ${picked.map(baseName).join(', ')}`);
  },
  async delete() {
    if (!archive || !selected.size) { status('삭제할 파일을 선택하세요', true); return; }
    if (!confirm(trText(`선택한 ${selected.size}개를 압축에서 삭제할까요?\n${[...selected].slice(0, 20).join('\n')}${selected.size > 20 ? '\n…' : ''}`))) return;
    archive = await busy('삭제 중', () =>
      invoke('delete_entries', { archive: archive.path, names: [...selected] }),
      { total: selected.size, current: [...selected].join('\n') });
    selected.clear();
    renderList();
    status('삭제했어요');
  },
  async test() {
    if (!archive) return;
    const r = await busy('테스트 중', () => invoke('test_archive', { path: archive.path }),
      { total: archive.entries.filter((e) => !e.is_dir).length, current: archive.path, doneMsg: (x) => String(x) });
    status('테스트 결과: ' + r);
  },
  async info() {
    if (!archive) return;
    const files = archive.entries.filter((e) => !e.is_dir).length;
    modal(`<h2>압축 정보</h2>
      <div class="help-text">
      파일: ${esc(archive.path)}<br>
      형식: ${esc(archive.format)}<br>
      파일 수: ${files}개<br>
      원래 크기: ${fmtSize(archive.total_size)}<br>
      압축된 크기: ${fmtSize(archive.total_compressed)}
      </div>
      <div class="buttons"><button class="btn primary" data-close-modal>닫기</button></div>`);
  },
  async close() {
    archive = null; cwd = ''; navBack = []; navForward = []; selected.clear();
    $('#title-path').textContent = '';
    document.title = 'OMA-Zip';
    renderList();
    status('닫았어요');
  },
  async selectall() {
    selected = new Set(visibleRows.map((r) => r.entry.name));
    syncSelectionUI();
    status(`전체 선택: ${selected.size}개`);
  },
  async selectnone() {
    selected.clear();
    syncSelectionUI();
    status('선택 해제했어요');
  },
  async selectinvert() {
    const next = new Set();
    for (const r of visibleRows) if (!selected.has(r.entry.name)) next.add(r.entry.name);
    selected = next;
    syncSelectionUI();
    status(`선택 반전: ${selected.size}개 선택됨`);
  },
  async settings() { settingsDialog(); },
  async deploy() { deployDialog(); },
  async cli() { toggleCli(); },
  async slots() { slotsDialog(); },
  async bookmarks() { editBookmark(-1); },
  async help() {
    modal(`<h2>OMA-Zip 사용법</h2>
    <div class="help-text">
      <b>열기</b> — 압축 파일을 창에 끌어다 놓거나 열기 버튼. zip, tar, tar.gz, tar.bz2, tar.xz, tar.zst, gz 등. 7z/rar는 p7zip이나 bsdtar가 있으면 열립니다. 열면 최상위 첫 폴더만 나오고, 폴더를 더블클릭하면 그 안이 보입니다. [전체 목록]으로 트리 전체를 볼 수 있습니다.<br>
      <b>바로 풀기</b> — 파일 선택 후 <b>풀기 경로 버튼</b> 클릭이나 <b>Ctrl+1~0</b>. 선택이 없으면 전체. 중복은 묻지 않고 덮어씁니다. 경로 버튼 오른쪽 클릭으로 10개까지 저장(단축키 Ctrl+1~0).<br>
      <b>드래그 풀기</b> — 선택한 파일을 경로 버튼/북마크에 끌어다 놓으면 바로 풀리고, 창 밖 파일관리자(Dolphin·바탕화면)로 끌어내면 그 폴더에 묻지 않고 바로 풀립니다.<br>
      <b>압축 저장</b> — 왼쪽 <b>북마크</b> 클릭하면 그 폴더에 압축 저장 창이 열리고, 파일을 북마크에 끌어다 놓으면 바로 zip으로 압축됩니다.<br>
      <b>추가/삭제</b> — 열린 압축에 파일 추가, 선택 삭제 (zip·tar 계열).<br>
      <b>마우스 뒤로/앞으로</b> — 폴더 이동 기록을 오갑니다 (Alt+←/→, Backspace도 뒤로). 파일 선택 창에서는 위 폴더로 갑니다.<br>
      <b>여러 개 선택</b> — 체크박스, Ctrl+클릭, Shift+클릭(범위), <b>Ctrl+A 전체 선택</b>, Esc 해제, 편집 메뉴에서 선택 반전. 마우스로는 <b>빈 곳에서 끌면 범위 선택</b>, 체크박스 열이나 Ctrl/Shift를 누른 채 행을 쓸어내려도 선택됩니다. 머리글 체크박스를 누르면 전체 선택/해제.<br>
      <b>중복 폴더 방지</b> — 압축 안에 최상위 폴더가 하나뿐이면 풀기 경로에 그 폴더를 또 만들지 않고 내용만 풉니다. 폴더를 끌어낼 때도 내용물을 직접 전달합니다.<br>
      <b>풀기 후 실행</b> — 풀기 경로를 오른쪽 클릭해 경로와 함께 deploy.sh·cargo run·env -u LD_LIBRARY_PATH -u WEBKIT_EXEC_PATH cargo run·install-appimage.sh 중 선택하거나 직접 입력해 저장하면, 그 경로로 풀기가 끝난 뒤 명령까지 한 번에 실행됩니다. 스크립트 파일이 풀기 경로에 없으면 내장 템플릿으로 만들어 주고, 이미 있으면 덮어쓰지 않습니다. 도구 메뉴의 전역 deploy 자동 실행도 그대로 쓸 수 있습니다.<br>
      <b>CLI 창</b> — 아래에 떠 있는 창(Ctrl+\`)에서 명령을 직접 실행하고 출력을 봅니다. 접기/닫기/중지 가능.<br>
      <b>멀티코어</b> — zip 압축/풀기는 파일마다 병렬, tar.gz/tar.bz2는 조각 병렬, tar.xz/tar.zst는 인코더 멀티스레드로 처리합니다.<br>
      설정은 ~/.config/bufflozip/settings.json 에 저장됩니다.
      </div>
      <div class="buttons"><button class="btn primary" data-close-modal>닫기</button></div>`);
  },
};

document.querySelectorAll('[data-act]').forEach((b) => {
  b.addEventListener('click', () => {
    document.querySelectorAll('.menu.open').forEach((m) => m.classList.remove('open'));
    actions[b.dataset.act]?.();
  });
});
document.querySelectorAll('.menu > button').forEach((b) => {
  b.addEventListener('click', (e) => {
    e.stopPropagation();
    const menu = b.parentElement;
    const was = menu.classList.contains('open');
    document.querySelectorAll('.menu.open').forEach((m) => m.classList.remove('open'));
    if (!was) menu.classList.add('open');
  });
});
document.addEventListener('click', () =>
  document.querySelectorAll('.menu.open').forEach((m) => m.classList.remove('open')));
$('#bookmark-add').addEventListener('click', () => editBookmark(-1));
$('#check-all').addEventListener('click', () => {
  // 일부만 선택된 상태(중간 표시)에서 눌러도 전체 선택이 되게 한다.
  // 브라우저마다 indeterminate 클릭 후 checked 값이 달라 그 값에 기대지 않는다.
  const allSelected = visibleRows.length > 0 &&
    visibleRows.every((r) => selected.has(r.entry.name));
  if (allSelected) actions.selectnone(); else actions.selectall();
});
$('#search').addEventListener('input', renderList);
let scrollRaf = 0;
$('#table-wrap')?.addEventListener('scroll', () => {
  if (visibleRows.length <= 300 || scrollRaf) return;
  scrollRaf = requestAnimationFrame(() => { scrollRaf = 0; renderList(); });
});
document.querySelectorAll('#files th').forEach((th) => {
  th.addEventListener('click', () => {
    if (!th.dataset.sort) return;
    if (sortKey === th.dataset.sort) sortAsc = !sortAsc;
    else { sortKey = th.dataset.sort; sortAsc = true; }
    renderList();
  });
});

document.addEventListener('keydown', async (e) => {
  // 글자 입력 칸에서만 단축키를 양보한다. 체크박스에 포커스가 있어도
  // (체크박스를 클릭한 뒤) Ctrl+A 전체 선택이 동작해야 한다.
  const ae = document.activeElement;
  const textInput = ae && ((ae.tagName === 'INPUT' &&
    ['text', 'search', 'password', 'number', 'email', 'url', 'tel'].includes(ae.type)) ||
    ae.tagName === 'TEXTAREA' || ae.tagName === 'SELECT' || ae.isContentEditable);
  if (textInput) return;
  if (document.querySelector('#modal-root .modal-back')) return;
  const key = (e.key || '').toLowerCase();
  if (e.ctrlKey && /^[0-9]$/.test(e.key)) {
    e.preventDefault();
    await extractToSlot((Number(e.key) + 9) % 10);
  } else if (e.ctrlKey && (key === 'o' || e.code === 'KeyO')) { e.preventDefault(); actions.open(); }
  else if (e.ctrlKey && (key === 'n' || e.code === 'KeyN')) { e.preventDefault(); actions.new(); }
  else if ((e.ctrlKey || e.metaKey) && (key === 'a' || e.code === 'KeyA')) { e.preventDefault(); actions.selectall(); }
  else if (e.ctrlKey && e.key === '`') { e.preventDefault(); toggleCli(); }
  else if (e.key === 'Escape' && selected.size) { actions.selectnone(); }
  else if (e.key === 'Delete') { actions.delete(); }
  else if (e.altKey && e.key === 'ArrowLeft') { e.preventDefault(); goBack(); }
  else if (e.altKey && e.key === 'ArrowRight') { e.preventDefault(); goForward(); }
  else if (e.key === 'Backspace' && cwd) {
    if (!goBack()) navigateTo(cwd.replace(/[^/]+\/$/, ''));
  }
});

// ---------- 마우스 뒤로/앞으로 버튼 ----------
// button 3 = 뒤로, 4 = 앞으로. WebKitGTK에서는 mousedown으로 들어온다.
// auxclick까지 같이 오면 두 번 움직이므로 짧은 시간 안 중복은 무시한다.
let lastNavButtonAt = 0;
function onNavMouseButton(ev) {
  if (ev.button !== 3 && ev.button !== 4) return;
  ev.preventDefault();
  ev.stopPropagation();
  const now = Date.now();
  if (now - lastNavButtonAt < 300) return;
  lastNavButtonAt = now;
  // 파일/폴더 선택 창이 떠 있으면 뒤로 = 위 폴더
  const pickUp = document.querySelector('#pick-up');
  if (pickUp) {
    if (ev.button === 3) pickUp.click();
    return;
  }
  if (document.querySelector('#modal-root .modal-back')) return;
  if (ev.button === 3) goBack();
  else goForward();
}
document.addEventListener('mousedown', onNavMouseButton, true);
document.addEventListener('auxclick', onNavMouseButton, true);

// ---------- CLI 창 (하단 float 패널) + deploy 자동 실행 ----------
let cliRunning = 0; // v21: 동시에 여러 명령 실행 가능 (실행 중 개수)
let cliCwd = ''; // 마지막으로 실행한 작업 폴더 (직접 명령 실행 시 재사용)

function toggleCli(force) {
  const panel = $('#cli-panel');
  const show = force !== undefined ? force : panel.hidden;
  panel.hidden = !show;
  if (show) {
    panel.classList.remove('collapsed');
    $('#cli-collapse').textContent = '▾';
  }
}
function cliPrint(text, stream) {
  const out = $('#cli-out');
  const div = document.createElement('div');
  div.className = 'cli-line' + (stream && stream !== 'stdout' ? ' ' + stream : '');
  div.textContent = text;
  out.appendChild(div);
  // 너무 쌓이면 앞부분 정리
  while (out.children.length > 2000) out.removeChild(out.firstChild);
  out.scrollTop = out.scrollHeight;
}
async function runCliCommand(command, cwd) {
  toggleCli(true);
  $('#cli-input').value = command;
  cliCwd = cwd || cliCwd;
  const prog = OMAProgress.start('CLI: ' + command, { current: cliCwd || '' });
  window.__omaCliProg = prog;
  try {
    await invoke('run_cli', { command, cwd: cliCwd || '' });
    cliRunning += 1;
    $('#cli-stop').disabled = false;
    // 실행 버튼은 막지 않는다: 한 앱이 실행 중이어도 다른 앱을 또 실행할 수 있다.
    const st = cliRunning > 1 ? `실행 중 ${cliRunning}개…` : '실행 중…';
    $('#cli-state').dataset.source = st; $('#cli-state').textContent = trText(st);
  } catch (e) {
    prog.error(String(e));
    cliPrint(trText('오류: ') + e, 'stderr');
    status('CLI 오류: ' + e, true);
  }
}
async function runDeploy(extractDest) {
  const dir = extractDest || settings.deploy_cwd || settings.last_dir || '';
  const trusted = settings.trusted_deploy_dirs || [];
  if (dir && !trusted.includes(dir)) {
    if (!confirm(`deploy 자동 실행 전 확인\n폴더: ${dir}\n명령: ${settings.deploy_command || './deploy.sh'}\n이 폴더를 신뢰하고 실행할까요?`)) { status('deploy 실행을 취소했어요'); return; }
    settings.trusted_deploy_dirs = [...trusted, dir]; await saveSettings();
  }
  const cmd = (settings.deploy_command || './deploy.sh').trim();
  // 작업 폴더: 설정값 우선, 없으면 방금 압축 푼 폴더
  const cwd = (settings.deploy_cwd || '').trim() || extractDest || '';
  status('deploy 실행: ' + cmd);
  await runCliCommand(cmd, cwd);
}
function deployDialog() {
  const m = modal(`
    <h2>deploy.sh 자동 실행 설정</h2>
    <p>압축 풀기가 <b>문제없이 끝나면</b> 아래 명령을 하단 CLI 창에서 바로 실행합니다.</p>
    <label><input type="checkbox" id="dp-auto" ${settings.deploy_auto ? 'checked' : ''}> 풀기 후 자동 실행</label>
    <label>실행 명령 (선택하거나 직접 입력)</label>
    ${commandFieldHtml('dp', settings.deploy_command || './deploy.sh')}
    <label>작업 폴더 (비우면 압축 푼 폴더)</label>
    <div class="row"><input type="text" id="dp-cwd" value="${esc(settings.deploy_cwd || '')}" placeholder="예: ~/tree">
    <button class="btn" id="dp-browse">찾아보기</button></div>
    <div class="buttons">
      <button class="btn" id="dp-run">지금 실행</button>
      <button class="btn" id="dp-cancel">취소</button>
      <button class="btn primary" id="dp-ok">저장</button>
    </div>`);
  wireCommandField(m, 'dp');
  async function collect() {
    settings.deploy_auto = m.querySelector('#dp-auto').checked;
    settings.deploy_command = commandFieldValue(m, 'dp') || './deploy.sh';
    settings.deploy_cwd = m.querySelector('#dp-cwd').value.trim();
    await saveSettings();
  }
  m.querySelector('#dp-browse').onclick = async () => {
    const picked = await pickPath('dir', m.querySelector('#dp-cwd').value.trim() || settings.deploy_cwd || settings.last_dir);
    if (picked) m.querySelector('#dp-cwd').value = picked[0];
  };
  m.querySelector('#dp-cancel').onclick = closeModal;
  m.querySelector('#dp-ok').onclick = async () => {
    await collect();
    closeModal();
    status(settings.deploy_auto
      ? `자동 실행 켬: 풀기 후 ${settings.deploy_command}`
      : '자동 실행 껐어요');
  };
  m.querySelector('#dp-run').onclick = async () => {
    await collect();
    closeModal();
    await runDeploy('');
  };
}
function setupCli() {
  listen('cli-output', (event) => cliPrint(event.payload.text, event.payload.stream));
  listen('cli-done', (event) => {
    const payload = event.payload || {};
    const code = typeof payload === 'object' ? payload.code : payload;
    cliRunning = typeof payload === 'object' && typeof payload.running === 'number'
      ? payload.running : Math.max(0, cliRunning - 1);
    if (cliRunning > 0) {
      if (window.__omaCliProg) window.__omaCliProg.update(cliRunning, 0, '');
      const st = cliRunning > 1 ? `실행 중 ${cliRunning}개…` : '실행 중…';
      $('#cli-state').dataset.source = st; $('#cli-state').textContent = trText(st);
      return;
    }
    $('#cli-stop').disabled = true;
    const cliStateText = code === 0 ? '완료 ✔' : code == null ? '중지됨' : `실패 (코드 ${code})`;
    $('#cli-state').dataset.source = cliStateText;
    $('#cli-state').textContent = trText(cliStateText);
    status(code === 0 ? 'CLI 완료 ✔' : 'CLI 종료: ' + $('#cli-state').textContent, code !== 0 && code != null);
    if (window.__omaCliProg) {
      if (code === 0 || code == null) window.__omaCliProg.done(trText(cliStateText));
      else window.__omaCliProg.error(trText(cliStateText));
      window.__omaCliProg = null;
    }
  });
  $('#cli-close').addEventListener('click', () => toggleCli(false));
  $('#cli-collapse').addEventListener('click', () => {
    const panel = $('#cli-panel');
    panel.classList.toggle('collapsed');
    $('#cli-collapse').textContent = panel.classList.contains('collapsed') ? '▴' : '▾';
  });
  $('#cli-clear').addEventListener('click', () => { $('#cli-out').innerHTML = ''; });
  $('#cli-run').addEventListener('click', () => {
    const cmd = $('#cli-input').value.trim();
    if (cmd) runCliCommand(cmd, cliCwd);
  });
  $('#cli-stop').addEventListener('click', async () => {
    try { await invoke('stop_cli'); } catch (e) { status('중지 오류: ' + e, true); }
  });
  $('#cli-input').addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      const cmd = e.target.value.trim();
      if (cmd) runCliCommand(cmd, cliCwd); // 실행 중이어도 또 실행 가능
    }
    e.stopPropagation();
  });
  // 제목줄 드래그로 높이 조절
  const head = $('#cli-head');
  head.addEventListener('mousedown', (e) => {
    if (e.target.tagName === 'BUTTON') return;
    const panel = $('#cli-panel');
    const startY = e.clientY, startH = panel.offsetHeight;
    panel.classList.remove('collapsed');
    function move(ev) {
      const h = Math.min(Math.max(startH + (startY - ev.clientY), 120), window.innerHeight * 0.8);
      panel.style.height = h + 'px';
    }
    function up() {
      document.removeEventListener('mousemove', move);
      document.removeEventListener('mouseup', up);
    }
    document.addEventListener('mousemove', move);
    document.addEventListener('mouseup', up);
  });
}

// 상단 오른쪽 언어·테마 선택 (한국어 옆 테마, BuffloTree v8와 동일)
$('#lang').addEventListener('change', async (e) => {
  currentLang = e.target.value === 'ko' ? 'ko' : 'en';
  if (settings) { settings.language = currentLang; await saveSettings(); }
  applyLanguage();
});
$('#theme').addEventListener('change', async (e) => {
  applyTheme(e.target.value);
  if (settings) { settings.theme = currentTheme; await saveSettings(); }
});

// ---------- 시작 ----------
(async () => {
  await loadSettings();
  if (settings && settings.update_check_on_start !== false && (settings.update_url || '').trim()) {
    setTimeout(() => checkUpdateFlow(false), 1500);
  }
  setupCli();
  await setupDrop();
  // v14: zip을 열 때마다 별도 새 창이 뜬다. 새 창은 주소의
  // ?file= 경로를, 첫 창(main)은 명령줄/대기 파일을 연다.
  // 네이티브 드래그가 실제로 시작됐는지 상태바로 바로 확인할 수 있게 한다.
  await listen('drag-out-started', (event) => {
    // v11: payload에 직접 추출 모드인지와, 복사 방식으로 떨어졌다면
    // 그 이유가 실려 온다. 복사 방식이면 중복 팝업이 뜰 수 있음을
    // 시작 시점에 상태바로 바로 알린다 (v10은 이 표시가 없어서
    // 왜 팝업이 뜨는지 알 수 없었다).
    const { id, direct, reason } = event.payload || {};
    if (dragState && dragState.dragId === id) {
      dragState.mode = 'native-armed';
      dragState.directExtract = !!direct;
      dragState.directDone = false;
      endDragUI();
    }
    if (direct) {
      status('드래그 시작됨 (직접 추출) — Dolphin·바탕화면에 놓으면 묻지 않고 바로 풀립니다');
    } else {
      status('드래그 시작됨 (복사 방식' + (reason ? ': ' + reason : '') + ') — 중복 파일 팝업이 뜰 수 있어요', true);
    }
  });
  await listen('drag-out-failed', (event) => {
    status('드래그 꺼내기 시작 실패 (GTK가 드래그를 시작하지 못했어요). 경로 버튼에 놓으면 바로 풀립니다', true);
    if (dragState && dragState.dragId === event.payload) {
      dragState.armed = false;
      dragState.nativeFailed = true;
      if (dragState.active) {
        dragState.mode = 'internal'; // 창 안 드래그로 이어간다
        $('#drag-ghost').hidden = false;
      }
    }
  });
  // Dolphin 직접 추출 완료/실패 (중복 팝업 없이 우리가 직접 푼 결과)
  await listen('drag-extract-done', (event) => {
    if (dragState) dragState.directDone = true;
    status('바로 풀었어요 ✔ ' + event.payload);
    OMAProgress.done(String(event.payload));
  });
  await listen('drag-extract-failed', (event) => {
    status('바로 풀기 실패: ' + event.payload, true);
    OMAProgress.error(String(event.payload));
  });
  await listen('drag-out-done', (event) => {
    // MOVE로 받으면 임시 파일이 옮겨가 캐시 경로가 낡으므로 비운다.
    dragOutCache.clear();
    const { dropped, direct } = event.payload || {};
    if (!dropped) { status('드래그를 취소했어요'); return; }
    if (direct) {
      // 직접 추출 완료 이벤트가 이미 왔으면 그 문구를 덮지 않는다.
      if (!(dragState && dragState.directDone)) {
        status('놓았어요 — 바로 푸는 중…');
        OMAProgress.start(trText('놓았어요 — 바로 푸는 중…'));
      }
    } else {
      status('파일관리자에 놓았어요 ✔ (복사 방식)');
    }
  });
  // 창 안 슬롯/북마크에 다시 놓은 경우 (KDE 모드: uri-list가 없어
  // tauri://drag-drop 대신 전용 내부 타입으로 좌표만 받는다.
  // 좌표는 GTK 논리 픽셀 = CSS 픽셀이라 dpr로 나누지 않는다.)
  await listen('drag-internal-drop', async (event) => {
    if (!archive) return;
    const { x, y } = event.payload || {};
    const el = document.elementFromPoint(x, y);
    const slotEl = el?.closest('.slot');
    if (slotEl) { await extractToSlot(Number(slotEl.dataset.slot)); return; }
    const bmEl = el?.closest('.bookmark');
    if (bmEl) {
      const bm = settings.bookmarks[Number(bmEl.dataset.bookmark)];
      await extractTo(bm.path, bm.label || bm.path);
    }
  });
  renderList();
  // Dolphin 우클릭 메뉴/명령줄 요청: 형식이 정해진 메뉴(tar.zst/zip)는
  // 바로 압축하고, "다음으로 압축하기..."는 형식 선택 화면을 연다.
  const params = new URLSearchParams(location.search);
  const queryFile = params.get('file');
  let request = null;
  if (params.get('request')) {
    request = await invoke('take_launch_request', { id: params.get('request') }).catch(() => null);
  } else if (queryFile) {
    request = { mode: 'extract', files: [queryFile] };
  } else {
    let label = 'main';
    try { label = window.__TAURI_INTERNALS__.metadata.currentWebview.label; } catch (e) { /* 무시 */ }
    if (label === 'main') {
      request = await invoke('take_initial_request').catch(() => null);
    }
  }
  if (request && request.files && request.files.length) {
    if (request.mode === 'compress' && request.files.length === 1 && ARCHIVE_RE.test(request.files[0])) {
      await openArchive(request.files[0]);
    } else if (request.mode === 'compress' && request.format) {
      await autoCompress(request.files, request.format);
    } else if (request.mode === 'compress') {
      const first = request.files[0].replace(/\/+$/, '');
      const parent = first.includes('/') ? first.slice(0, first.lastIndexOf('/')) || '/' : '';
      await newCompress(request.files, parent);
    } else {
      await openArchive(request.files[0]);
    }
  }
})();

// ---------- v35 도구 ----------
function conflictDialog(conflicts) {
  return new Promise((resolve) => {
    const m = modal(`<h2>${t('충돌 파일', 'Conflicting files')} ${conflicts.length}${t('개', '')}</h2>
      <div class="help-text">${conflicts.slice(0, 30).map((c) => `${esc(c.name)} (${fmtSize(c.existing_size)} → ${fmtSize(c.new_size)})`).join('<br>')}${conflicts.length > 30 ? '<br>…' : ''}</div>
      <div class="buttons" style="flex-wrap:wrap">
        <button class="btn" data-pol="overwrite">${t('덮어쓰기', 'Overwrite')}</button>
        <button class="btn" data-pol="skip">${t('건너뛰기', 'Skip')}</button>
        <button class="btn" data-pol="rename">${t('이름 변경', 'Rename')}</button>
        <button class="btn" data-pol="newer">${t('최신 파일만', 'Newer only')}</button>
        <button class="btn primary" data-pol="trash">${t('휴지통 백업 후 덮어쓰기', 'Trash backup then overwrite')}</button>
        <button class="btn" data-pol="">${t('취소', 'Cancel')}</button>
      </div>`);
    m.querySelectorAll('[data-pol]').forEach((b) => b.onclick = () => { closeModal(m); resolve(b.dataset.pol || null); });
  });
}
function showText(title, text) {
  modal(`<h2>${esc(title)}</h2><div class="help-text" style="white-space:pre-wrap;word-break:break-all">${esc(text)}</div>
    <div class="buttons"><button class="btn primary" data-close-modal>${t('닫기', 'Close')}</button></div>`);
}
async function v35Action(act) {
  try {
    if (act === 'recent' || act === 'favorites') {
      const list = act === 'recent' ? (settings.recent_files || []) : (settings.favorites || []);
      const m = modal(`<h2>${act === 'recent' ? t('최근 파일', 'Recent files') : t('즐겨찾기', 'Favorites')}</h2>
        <div class="input-list">${list.length ? list.map((x, i) => `<div class="item"><span>${esc(x)}</span><button data-open="${i}">${t('열기', 'Open')}</button></div>`).join('') : '<div class="item">없어요</div>'}</div>
        ${archive && act === 'favorites' ? `<div class="buttons"><button class="btn" id="fav-add">${t('현재 파일 즐겨찾기 추가', 'Add current to favorites')}</button></div>` : ''}
        <div class="buttons"><button class="btn primary" data-close-modal>${t('닫기', 'Close')}</button></div>`);
      m.querySelectorAll('[data-open]').forEach((b) => b.onclick = async () => { closeModal(m); await openArchive(list[Number(b.dataset.open)]); });
      const add = m.querySelector('#fav-add');
      if (add) add.onclick = async () => {
        settings.favorites = [...new Set([archive.path, ...(settings.favorites || [])])];
        await saveSettings(); closeModal(m); status('즐겨찾기에 넣었어요');
      };
      return;
    }
    if (!archive && !['repair', 'join'].includes(act)) { status('먼저 압축 파일을 여세요', true); return; }
    if (act === 'checksum') {
      const lines = await busy('SHA-256·CRC 검사표 만드는 중', () => invoke('checksum_manifest', { path: archive.path }), { total: archive.entries.length });
      showText('SHA-256 · CRC 검사표', lines.map((l) => `${l.sha256}  ${l.crc32}  ${l.size}  ${l.name}`).join('\n'));
    } else if (act === 'preview') {
      const name = [...selected][0];
      if (!name) { status('미리볼 파일을 선택하세요', true); return; }
      const pv = await invoke('preview_entry', { archive: archive.path, name });
      if (pv.kind === 'image') modal(`<h2>${esc(name)}</h2><img src="${pv.data_url}" style="max-width:100%"><div class="buttons"><button class="btn primary" data-close-modal>닫기</button></div>`);
      else showText(name, pv.text);
    } else if (act === 'rename') {
      const name = [...selected][0];
      if (!name) { status('이름 바꿀 파일을 선택하세요', true); return; }
      const m = modal(`<h2>${t('이름 변경 / 폴더 이동', 'Rename / move')}</h2><input type="text" id="rn-new" value="${esc(name)}">
        <div class="buttons"><button class="btn" data-close-modal>취소</button><button class="btn primary" id="rn-ok">변경</button></div>`);
      m.querySelector('#rn-ok').onclick = async () => {
        const nn = m.querySelector('#rn-new').value.trim(); closeModal(m);
        archive = await busy('이름 바꾸는 중', () => invoke('rename_entry', { archive: archive.path, old: name, new: nn }), { total: 1 });
        selected.clear(); renderList(); status('이름 바꿨어요');
      };
    } else if (act === 'comment') {
      let cur = '';
      try { cur = await invoke('zip_comment', { archive: archive.path }); } catch (e) { status(String(e), true); return; }
      const m = modal(`<h2>${t('주석 편집', 'Edit comment')}</h2><input type="text" id="cm-text" value="${esc(cur)}">
        <div class="buttons"><button class="btn" data-close-modal>취소</button><button class="btn primary" id="cm-ok">저장</button></div>`);
      m.querySelector('#cm-ok').onclick = async () => {
        archive = await invoke('set_zip_comment', { archive: archive.path, comment: m.querySelector('#cm-text').value });
        closeModal(m); status('주석 저장했어요');
      };
    } else if (act === 'convert') {
      const m = modal(`<h2>${t('형식 변환', 'Convert format')}</h2>
        <select id="cv-fmt">${['zip','7z','tar.zst','tar.gz','tar.xz','tar'].map((f) => `<option value="${f}">.${f}</option>`).join('')}</select>
        <div class="buttons"><button class="btn" data-close-modal>취소</button><button class="btn primary" id="cv-ok">변환</button></div>`);
      m.querySelector('#cv-ok').onclick = async () => {
        const fmt = m.querySelector('#cv-fmt').value; closeModal(m);
        const dest = archive.path.replace(/\.(zip|7z|rar|tar(\.(gz|xz|bz2|zst))?|tgz|txz|tzst)$/i, '') + '.' + fmt;
        if (!confirm(`${dest} 로 변환할까요?`)) return;
        const r = await busy('변환 중', () => invoke('convert_format', { src: archive.path, dest, options: compressOptions() }), { bytes: true });
        status(`변환했어요 → ${r.dest}`); await openArchive(r.dest);
      };
    } else if (act === 'repair') {
      const picked = await pickPath('archive', settings.last_dir);
      if (!picked) return;
      const dest = picked[0].replace(/\.zip$/i, '') + '-repaired.zip';
      const r = await busy('손상 zip 복구 중', () => invoke('repair_zip', { src: picked[0], dest }), { total: 1 });
      status(`복구했어요: ${r.files}개 → ${r.dest}`); await openArchive(r.dest);
    } else if (act === 'join') {
      const picked = await pickPath('archive', settings.last_dir);
      if (!picked) return;
      const missing = await invoke('missing_parts', { path: picked[0] });
      if (missing.length) { showText(t('누락된 분할 조각', 'Missing split parts'), missingPartsGuide(missing)); return; }
      const dest = picked[0].replace(/\.\d{3}$/, '');
      const r = await busy('분할 합치는 중', () => invoke('split_join', { first: picked[0], dest }), { bytes: true });
      status(`합쳤어요 → ${r.dest}`);
    } else if (act === 'resplit') {
      const m = modal(`<h2>${t('다시 나누기', 'Re-split')}</h2><label>조각 크기 MB</label><input type="number" id="sp-mb" value="100">
        <div class="split-guide">${t('파일 분할 안내: 조각은 이름.001, .002… 순서로 만들어지고, 개수는 전체 크기를 조각 크기로 나눈 값(올림)입니다. 합칠 때는 모든 조각을 같은 폴더에 두고 .001을 열면 자동으로 찾아 풉니다.', 'Split guide: parts are named .001, .002…; the count is total size divided by part size (rounded up). To join, keep all parts in one folder and open .001.')}</div>
        <div class="buttons"><button class="btn" data-close-modal>취소</button><button class="btn primary" id="sp-ok">나누기</button></div>`);
      m.querySelector('#sp-ok').onclick = async () => {
        const mb = Number(m.querySelector('#sp-mb').value) || 100; closeModal(m);
        const parts = await invoke('split_file', { src: archive.path, partBytes: mb * 1024 * 1024 });
        showText(t('파일 분할 완료 안내', 'Split complete'),
          t(`조각 크기 ${mb}MB로 ${parts.length}개 조각이 만들어졌습니다.\n`, `Created ${parts.length} parts of ${mb}MB each.\n`)
          + parts.join('\n')
          + t('\n\n합치는 방법: 모든 조각을 같은 폴더에 두고 .001 파일을 열면 나머지를 자동으로 찾아 풉니다. 도구 메뉴의 분할 합치기로 하나의 파일로 합칠 수도 있습니다. 조각이 하나라도 빠지면 열 수 없으니 전부 함께 보관·전송하세요.',
              '\n\nTo join: keep all parts in one folder and open the .001 file; the rest are found automatically. You can also join them into one file from the Tools menu. If any part is missing it cannot be opened, so keep and send all parts together.'));
      };
    } else if (act === 'searchcontents') {
      const m = modal(`<h2>${t('내부 내용 검색', 'Search contents')}</h2><input type="text" id="sc-q" placeholder="찾을 글자">
        <div class="buttons"><button class="btn" data-close-modal>취소</button><button class="btn primary" id="sc-ok">검색</button></div>`);
      m.querySelector('#sc-ok').onclick = async () => {
        const q = m.querySelector('#sc-q').value.trim(); closeModal(m);
        const hits = await busy('내용 검색 중', () => invoke('search_contents', { archive: archive.path, query: q }), { total: archive.entries.length });
        showText(`내용 검색: ${q}`, hits.length ? hits.join('\n') : '찾은 파일이 없어요');
      };
    } else if (act === 'duplicates') {
      const groups = await busy('중복 파일 찾는 중', () => invoke('find_duplicates', { archive: archive.path }), { total: archive.entries.length });
      showText('중복 파일', groups.length ? groups.map((g) => g.join('  =  ')).join('\n') : '중복이 없어요');
    } else if (act === 'bomb') {
      const r = await invoke('bomb_report', { path: archive.path });
      showText('압축 폭탄 탐지', `등급: ${r.level}\n압축률: ${r.ratio.toFixed(1)}배\n항목: ${r.entries}개\n풀린 크기: ${fmtSize(r.total_size)}\n${r.warnings.join('\n')}`);
    } else if (act === 'password') {
      const m = modal(`<h2>${t('암호로 풀기 (AES-256)', 'Extract with password (AES-256)')}</h2>
        <input type="password" id="pw-text" placeholder="암호">
        <label style="display:flex;gap:4px;align-items:center"><input type="checkbox" id="pw-keyring"> 키링에서 불러오기/저장</label>
        <div class="buttons"><button class="btn" data-close-modal>취소</button><button class="btn primary" id="pw-ok">풀기</button></div>`);
      m.querySelector('#pw-ok').onclick = async () => {
        let pw = m.querySelector('#pw-text').value;
        if (m.querySelector('#pw-keyring').checked && !pw) {
          try { pw = await invoke('keyring_load'); } catch (e) { status(String(e), true); return; }
        }
        if (m.querySelector('#pw-keyring').checked && pw) invoke('keyring_store', { password: pw }).catch(() => {});
        settings._password = pw; closeModal(m);
        await extractTo(settings.last_dir || '~');
      };
    }
  } catch (e) { status('오류: ' + e, true); }
}
document.querySelectorAll('[data-v35]').forEach((b) => b.addEventListener('click', () => {
  document.querySelectorAll('.menu.open').forEach((m) => m.classList.remove('open'));
  v35Action(b.dataset.v35);
}));
