use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Slot {
    pub label: String,
    pub path: String,
    /// 이 경로로 풀기 성공 후 바로 실행할 명령 (예: ./deploy.sh, cargo run,
    /// ./build-appimage.sh, ./build-fast.sh, 직접 입력). 비우면 실행 안 함.
    #[serde(default)]
    pub command: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub extract_slots: Vec<Slot>, // 항상 10개 (1줄)
    pub bookmarks: Vec<Slot>,     // 압축 저장 북마크
    pub last_dir: String,
    /// 압축 풀기 성공 후 deploy.sh 자동 실행 여부
    #[serde(default)]
    pub deploy_auto: bool,
    /// 실행할 스크립트/명령 (예: ./deploy.sh 또는 ~/tree/deploy.sh)
    #[serde(default = "default_deploy_command")]
    pub deploy_command: String,
    /// 작업 폴더: 비우면 압축 푼 폴더에서 실행
    #[serde(default)]
    pub deploy_cwd: String,
    /// 화면 언어: 기본 영어("en"), 설정에서 한국어("ko") 선택 가능
    #[serde(default = "default_language")]
    pub language: String,
    /// 화면 테마: BuffloTree v8 공통 6종 (어두운 3 + 차분한 3), 기본 카페 카라멜
    #[serde(default = "default_theme")]
    pub theme: String,
    /// 기본 압축 형식 (예: "tar.zst"). Dolphin 우클릭 압축도 이 설정을 따른다.
    #[serde(default = "default_format")]
    pub default_format: String,
    /// 분할 크기 GB (0=분할 안 함, 1~5). tar.zst에서만 쓴다.
    #[serde(default = "default_split_gb")]
    pub split_gb: u64,
    /// tar.zst 압축 수준 1/3/9
    #[serde(default = "default_level")]
    pub zstd_level: i32,
    /// 이미 압축된 파일(zip/mp4/jpg 등)은 저장만 하고 다시 압축하지 않기
    #[serde(default = "default_true")]
    pub skip_compressed: bool,
    #[serde(default)] pub recent_files: Vec<String>,
    #[serde(default)] pub favorites: Vec<String>,
    #[serde(default)] pub conflict_policy: String,
    #[serde(default)] pub zstd_threads: usize,
    #[serde(default)] pub exclude_patterns: Vec<String>,
    #[serde(default)] pub profile: String,
    #[serde(default)] pub after_open_folder: bool,
    #[serde(default)] pub after_notify: bool,
    #[serde(default)] pub after_script: String,
    #[serde(default)] pub trusted_deploy_dirs: Vec<String>,
    /// v36: 업데이트 확인 URL (JSON: {"version":"0.37.0","download_url":"https://...","notes":"..."}).
    /// 비우면 확인하지 않는다. 강제 업데이트는 하지 않는다.
    #[serde(default)] pub update_url: String,
    /// v36: 시작할 때 업데이트 확인 (URL이 있을 때만)
    #[serde(default = "default_true")] pub update_check_on_start: bool,
    /// Dolphin 우클릭 메뉴 자동 등록 여부. 설정에서 제거하면 꺼지고,
    /// 다음 실행 때 다시 만들지 않는다.
    #[serde(default = "default_true")] pub dolphin_menu: bool,
}
fn default_format() -> String { "tar.zst".into() }
fn default_split_gb() -> u64 { 2 }
fn default_level() -> i32 { 1 }
fn default_true() -> bool { true }

fn default_theme() -> String {
    "caramel".into()
}

fn default_language() -> String {
    "en".into()
}

fn default_deploy_command() -> String {
    "./deploy.sh".into()
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn settings_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"));
    base.join("bufflozip").join("settings.json")
}

fn default_settings() -> Settings {
    let h = home();
    let slot = |label: &str, p: PathBuf| Slot {
        label: label.into(),
        path: p.to_string_lossy().into_owned(),
        command: String::new(),
    };
    let mut slots = vec![
        slot("Downloads", h.join("Downloads")),
        slot("Home", h.clone()),
        slot("Documents", h.join("Documents")),
        slot("Desktop", h.join("Desktop")),
    ];
    while slots.len() < 10 {
        slots.push(Slot {
            label: String::new(),
            path: String::new(),
            command: String::new(),
        });
    }
    Settings {
        bookmarks: vec![
            slot("Downloads", h.join("Downloads")),
            slot("Home", h.clone()),
            slot("Documents", h.join("Documents")),
        ],
        extract_slots: slots,
        last_dir: h.to_string_lossy().into_owned(),
        deploy_auto: false,
        deploy_command: default_deploy_command(),
        deploy_cwd: String::new(),
        language: default_language(),
        theme: default_theme(),
        default_format: default_format(),
        split_gb: default_split_gb(),
        zstd_level: default_level(),
        skip_compressed: true,
        recent_files: Vec::new(), favorites: Vec::new(), conflict_policy: "ask".into(),
        zstd_threads: 0, exclude_patterns: Vec::new(), profile: "균형".into(),
        after_open_folder: false, after_notify: true, after_script: String::new(),
        trusted_deploy_dirs: Vec::new(),
        update_url: String::new(),
        update_check_on_start: true,
        dolphin_menu: true,
    }
}

fn expand(path: &str) -> PathBuf {
    let p = path.trim();
    if p == "~" {
        home()
    } else if let Some(rest) = p.strip_prefix("~/") {
        home().join(rest)
    } else {
        PathBuf::from(p)
    }
}

#[tauri::command]
fn get_settings() -> Settings {
    let path = settings_path();
    let mut s: Settings = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(default_settings);
    while s.extract_slots.len() < 10 {
        s.extract_slots.push(Slot {
            label: String::new(),
            path: String::new(),
            command: String::new(),
        });
    }
    s.extract_slots.truncate(10); // v41: 10개 1줄만
    if s.language != "ko" { s.language = "en".into(); }
    if !matches!(s.theme.as_str(), "dark-green" | "navy" | "dark-gray" | "caramel" | "light-gray" | "slate") {
        s.theme = default_theme();
    }
    if !matches!(s.default_format.as_str(), "zip" | "tar" | "tar.gz" | "tar.bz2" | "tar.xz" | "tar.zst" | "7z") {
        s.default_format = default_format();
    }
    if s.split_gb > 5 { s.split_gb = default_split_gb(); }
    if !matches!(s.zstd_level, 1 | 3 | 9) { s.zstd_level = default_level(); }
    s
}

static SETTINGS_LOCK: Mutex<()> = Mutex::new(());

#[tauri::command]
fn save_settings(settings: Settings) -> Result<(), String> {
    // 창이 여러 개면 동시에 저장할 수 있다. 잠그고 임시 파일에 쓴 뒤
    // rename해서, 중간에 겹쳐도 설정 파일이 깨지지 않게 한다.
    let _guard = SETTINGS_LOCK.lock().map_err(|e| e.to_string())?;
    let path = settings_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

#[tauri::command]
fn home_dir() -> String {
    home().to_string_lossy().into_owned()
}

/// Dolphin 우클릭 메뉴/명령줄로 넘어온 실행 요청.
/// mode: "compress"(format이 있으면 그 형식으로 바로 압축, 없으면
///       압축 화면만 열고 자동 실행 안 함) |
///       "extract"(압축 파일 열기/풀기 화면) | "open"(기존 파일 연결)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchRequest {
    pub mode: String,
    #[serde(default)]
    pub format: String,
    pub files: Vec<String>,
}

/// 인자 해석만 따로 (시험 가능하게).
/// --compress tar.zst 파일들 / --compress zip 파일들: 그 형식으로 바로 압축
/// --compress-dialog 파일들, --compress 파일들: 형식 선택 화면 열기
/// --extract/--open 파일들: 열기. "--" 뒤는 전부 경로다.
fn parse_launch_args(args: &[String]) -> (String, String, Vec<String>) {
    let mut mode = String::new();
    let mut format = String::new();
    let mut paths = Vec::new();
    let mut only_paths = false;
    let mut want_format = false;
    for a in args {
        if only_paths {
            paths.push(a.clone());
            continue;
        }
        if want_format {
            want_format = false;
            if matches!(a.as_str(), "tar.zst" | "zip" | "7z" | "tar.gz" | "tar.xz" | "tar.bz2" | "tar") {
                format = a.clone();
                continue;
            }
            // 형식이 아니면 경로로 취급한다 (옛 --compress 파일들 호환).
            paths.push(a.clone());
            continue;
        }
        match a.as_str() {
            "--compress" => { mode = "compress".into(); want_format = true; }
            "--compress-dialog" => mode = "compress".into(),
            "--extract" | "--open" => mode = "extract".into(),
            "--" => only_paths = true,
            _ if a.starts_with('-') => {}
            _ => paths.push(a.clone()),
        }
    }
    (mode, format, paths)
}

fn canonical_existing(paths: &[String]) -> Vec<String> {
    paths
        .iter()
        .filter_map(|a| {
            let p = Path::new(a);
            if p.exists() {
                Some(
                    p.canonicalize()
                        .unwrap_or_else(|_| p.to_path_buf())
                        .to_string_lossy()
                        .into_owned(),
                )
            } else {
                None
            }
        })
        .collect()
}

/// 명령줄/파일 연결/Dolphin 메뉴로 넘어온 요청.
/// 모드 지정이 없으면 기존 동작 유지: 압축 파일 하나면 열기,
/// 그 외 파일/폴더면 압축 화면.
fn arg_launch_request() -> LaunchRequest {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mode, format, paths) = parse_launch_args(&args);
    let files = canonical_existing(&paths);
    let mode = if !mode.is_empty() {
        mode
    } else if files.len() == 1 && zipcore::is_archive_name(&files[0]) {
        "extract".into()
    } else if files.is_empty() {
        "open".into()
    } else {
        "compress".into()
    };
    LaunchRequest { mode, format, files }
}

static INITIAL_REQUEST: Mutex<Option<LaunchRequest>> = Mutex::new(None);
static PENDING_REQUESTS: Mutex<Option<std::collections::HashMap<String, LaunchRequest>>> =
    Mutex::new(None);
static REQUEST_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// 첫 창(main)이 가져가는 시작 요청 (한 번 가져가면 비워진다)
#[tauri::command]
fn take_initial_request() -> Option<LaunchRequest> {
    INITIAL_REQUEST.lock().ok().and_then(|mut g| g.take())
}

/// 새 창이 주소의 ?request= 번호로 가져가는 요청
#[tauri::command]
fn take_launch_request(id: String) -> Option<LaunchRequest> {
    PENDING_REQUESTS
        .lock()
        .ok()
        .and_then(|mut g| g.as_mut().and_then(|m| m.remove(&id)))
}

// ---------- Dolphin 우클릭 메뉴 (KIO servicemenu) ----------
// 설치 방식(.deb / ~/.local / AppImage)과 무관하게, 실행될 때마다
// ~/.local/share/kio/servicemenus/ 에 현재 실행 파일 경로로 다시 써서
// 메뉴가 항상 지금 설치본을 가리키게 한다. 내용이 같으면 건드리지 않는다.

fn desktop_exec_escape(path: &str) -> String {
    // Desktop Entry Exec: 큰따옴표 안에서는 " ` $ \ 를 이스케이프하고
    // %는 필드 코드라 %%로 쓴다.
    let mut out = String::new();
    for c in path.chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '%' => out.push_str("%%"),
            _ => out.push(c),
        }
    }
    out
}

const ARCHIVE_MIMES: &str = "application/zip;application/java-archive;application/x-tar;application/x-compressed-tar;application/gzip;application/x-bzip-compressed-tar;application/x-bzip2;application/x-xz-compressed-tar;application/x-xz;application/x-zstd-compressed-tar;application/zstd;application/x-7z-compressed;application/vnd.rar;application/x-rar-compressed;";

fn servicemenu_contents(exec_path: &str) -> Vec<(&'static str, String)> {
    let exec = desktop_exec_escape(exec_path);
    vec![
        (
            "omazip-compress.desktop",
            format!(
                "[Desktop Entry]\nType=Service\nX-KDE-ServiceTypes=KonqPopupMenu/Plugin\nServiceTypes=KonqPopupMenu/Plugin\nMimeType=all/allfiles;inode/directory;\nX-KDE-Protocols=file\nActions=omazipCompressTarZst;omazipCompressZip;omazipCompressDialog;\nX-KDE-Priority=TopLevel\nIcon=application-x-archive\n\n[Desktop Action omazipCompressTarZst]\nName=폴더이름.tar.zst로 압축하기\nName[en_US]=Compress to folder-name.tar.zst\nIcon=application-x-archive\nExec=\"{exec}\" --compress tar.zst %F\n\n[Desktop Action omazipCompressZip]\nName=폴더이름.zip으로 압축하기\nName[en_US]=Compress to folder-name.zip\nIcon=application-x-archive\nExec=\"{exec}\" --compress zip %F\n\n[Desktop Action omazipCompressDialog]\nName=다음으로 압축하기...\nName[en_US]=Compress to...\nIcon=application-x-archive\nExec=\"{exec}\" --compress-dialog %F\n"
            ),
        ),
        (
            "omazip-extract.desktop",
            format!(
                "[Desktop Entry]\nType=Service\nX-KDE-ServiceTypes=KonqPopupMenu/Plugin\nServiceTypes=KonqPopupMenu/Plugin\nMimeType={ARCHIVE_MIMES}\nX-KDE-Protocols=file\nActions=omazipExtract;\nX-KDE-Priority=TopLevel\nIcon=application-x-archive\n\n[Desktop Action omazipExtract]\nName=OMA-Zip으로 풀기/열기\nName[en_US]=Extract/Open with OMA-Zip\nIcon=application-x-archive\nExec=\"{exec}\" --extract %F\n"
            ),
        ),
    ]
}

fn servicemenu_dir() -> PathBuf {
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".local/share"));
    data_home.join("kio/servicemenus")
}

fn servicemenu_exec_path() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::current_exe().ok())
}

#[cfg(target_os = "linux")]
fn register_dolphin_servicemenus() -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    // AppImage는 current_exe가 임시 마운트 경로라 APPIMAGE 환경변수를 쓴다.
    let exe = servicemenu_exec_path().ok_or("실행 파일 경로를 찾지 못했어요")?;
    let dir = servicemenu_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for (name, body) in servicemenu_contents(&exe.to_string_lossy()) {
        let path = dir.join(name);
        let same = std::fs::read_to_string(&path).map(|old| old == body).unwrap_or(false);
        if !same {
            std::fs::write(&path, &body).map_err(|e| e.to_string())?;
        }
        // KIO는 실행 권한 없는 servicemenu를 거부한다.
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn register_dolphin_servicemenus() -> Result<(), String> {
    Err("Dolphin 메뉴는 리눅스에서만 됩니다".into())
}

fn remove_dolphin_servicemenus() -> Result<(), String> {
    let dir = servicemenu_dir();
    for name in ["omazip-compress.desktop", "omazip-extract.desktop"] {
        let path = dir.join(name);
        if path.exists() {
            std::fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[tauri::command]
fn dolphin_menu_status() -> bool {
    servicemenu_dir().join("omazip-compress.desktop").exists()
}

#[tauri::command]
fn install_dolphin_menu() -> Result<String, String> {
    register_dolphin_servicemenus()?;
    let mut s = get_settings();
    s.dolphin_menu = true;
    save_settings(s)?;
    Ok(servicemenu_dir().to_string_lossy().into_owned())
}

#[tauri::command]
fn remove_dolphin_menu() -> Result<(), String> {
    remove_dolphin_servicemenus()?;
    let mut s = get_settings();
    s.dolphin_menu = false;
    save_settings(s)
}

// ---------- 단일 인스턴스 (파일 더블클릭하면 떠 있는 창에서 열기) ----------
// 두 번째 실행은 Unix 소켓으로 첫 인스턴스에 파일 경로를 보내고 종료한다.
// 첫 인스턴스는 창을 앞으로 가져오고 화면에 'open-archive-file' 이벤트를 보낸다.

static APP_HANDLE: Mutex<Option<tauri::AppHandle>> = Mutex::new(None);

fn single_instance_socket() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        let dir = PathBuf::from(dir);
        if dir.is_absolute() {
            return dir.join("bufflozip.sock");
        }
    }
    let user = std::env::var("USER").unwrap_or_else(|_| "user".into());
    std::env::temp_dir().join(format!("bufflozip-{user}.sock"))
}

fn bring_to_front(window: &tauri::WebviewWindow) {
    // v15: v14에서도 뒤로 숨는다는 지적 재확인.
    // 원인: 새 창을 만들어도 KWin(X11) 포커스 가로채기 방지 때문에
    // 활성화(포커스)가 안 넘어가는 경우가 있는데, v14는 항상-위를
    // 1.2초 만에 무조건 풀었다. 포커스를 못 받은 창은 항상-위가
    // 풀리는 순간 원래 활성 창(Dolphin 등) 뒤로 다시 가라앉는다.
    // 그래서 "포커스를 실제로 받을 때까지" 항상-위를 유지하고,
    // 그 사이 여러 번 show/focus를 다시 요청한다. 사용자가 창을
    // 클릭해 포커스가 오면 그때 항상-위를 푼다. 끝내 포커스가
    // 안 오면 20초 뒤에 풀되 마지막으로 한 번 더 앞으로 요청하고
    // 작업 표시줄 주의 표시를 남긴다.
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_always_on_top(true);
    let _ = window.set_focus();
    let _ = window.request_user_attention(Some(tauri::UserAttentionType::Critical));
    let window = window.clone();
    std::thread::spawn(move || {
        // 처음 3.5초는 촘촘히, 이후 20초까지는 0.5초 간격으로 확인.
        let mut waited_ms = 0u64;
        let mut focused_since_ms: Option<u64> = None;
        loop {
            let step = if waited_ms < 3500 { 150 } else { 500 };
            std::thread::sleep(std::time::Duration::from_millis(step));
            waited_ms += step;
            if window.is_focused().unwrap_or(false) {
                // 포커스를 받았으면 잠깐 더 위에 뒀다가 푼다.
                let since = *focused_since_ms.get_or_insert(waited_ms);
                if waited_ms - since >= 600 {
                    let _ = window.set_always_on_top(false);
                    let _ = window.show();
                    let _ = window.set_focus();
                    return;
                }
                continue;
            }
            focused_since_ms = None;
            if waited_ms >= 20_000 {
                let _ = window.set_always_on_top(false);
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
                let _ = window
                    .request_user_attention(Some(tauri::UserAttentionType::Critical));
                return;
            }
            // 아직 포커스가 없으면 위에 붙잡아 두고 다시 요청한다.
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_always_on_top(true);
            let _ = window.set_focus();
        }
    });
}

/// 새 창이 뜬 뒤 기존 OMA-Zip 창들을 닫는다 (v16).
/// 새 창을 먼저 만든 뒤에 닫으므로 앱이 종료되지 않는다.
fn close_other_windows(app: &tauri::AppHandle, keep_label: &str) {
    // v21: CLI 명령(빌드한 앱 실행 등)이 돌고 있는 창은 닫지 않는다.
    // 그 앱이 실행 중이어도 다른 zip/앱을 새로 열 수 있어야 한다.
    let busy: Vec<String> = cli_jobs()
        .as_ref()
        .map(|m| m.values().map(|j| j.window_label.clone()).collect())
        .unwrap_or_default();
    for (label, window) in app.webview_windows() {
        if label != keep_label && !busy.contains(&label) {
            let _ = window.close();
        }
    }
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        bring_to_front(&window);
    }
}

static WINDOW_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// zip을 열 때마다 별도 새 창을 띄운다 (v14).
/// 기존 창을 끌어올리는 방식은 X11/KWin 포커스 가로채기 방지 때문에
/// 뒤로 숨는 일이 반복돼, 새 창이 맨 앞에 뜨는 방식으로 바꿨다.
/// (기존 방식은 소켓 스레드에서 창 표시/포커스를 호출했고,
/// always-on-top을 0.4초 만에 풀어 활성화 전에 다시 뒤로 갈 수 있었다.)
/// v16부터 새 창이 뜬 뒤 기존 창은 닫는다 (창이 쌓이는 문제 방지).
/// 창 상태(압축·선택·폴더)는 창마다 따로인 프론트 상태라 섞이지 않는다.
fn open_new_window(app: &tauri::AppHandle, request: Option<LaunchRequest>, close_others: bool) {
    let app = app.clone();
    let _ = app.clone().run_on_main_thread(move || {
        let n = WINDOW_COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let label = format!("win-{n}");
        let (url, title) = match &request {
            Some(req) if !req.files.is_empty() => {
                let id = format!(
                    "req-{}",
                    REQUEST_COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
                );
                if let Ok(mut guard) = PENDING_REQUESTS.lock() {
                    guard
                        .get_or_insert_with(Default::default)
                        .insert(id.clone(), req.clone());
                }
                let first = Path::new(&req.files[0])
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| req.files[0].clone());
                let title = if req.mode == "compress" {
                    format!("{first} — OMA-Zip 압축")
                } else {
                    format!("{first} — OMA-Zip")
                };
                (format!("index.html?request={id}"), title)
            }
            _ => ("index.html".to_string(), "OMA-Zip".to_string()),
        };
        match tauri::WebviewWindowBuilder::new(&app, &label, tauri::WebviewUrl::App(url.into()))
            .title(title)
            .inner_size(1100.0, 720.0)
            .min_inner_size(760.0, 480.0)
            .always_on_top(true)
            .focused(true)
            .build()
        {
            Ok(window) => {
                bring_to_front(&window);
                if close_others {
                    close_other_windows(&app, &label);
                }
            }
            Err(_) => {
                if let Some(req) = request {
                    if let Ok(mut guard) = INITIAL_REQUEST.lock() {
                        *guard = Some(req);
                    }
                }
                show_main_window(&app);
            }
        }
    });
}

fn deliver_request(request: LaunchRequest) {
    let handle = APP_HANDLE.lock().ok().and_then(|g| g.clone());
    match handle {
        Some(app) => {
            if request.files.is_empty() {
                open_new_window(&app, None, true);
            } else if request.mode == "compress" {
                // 선택한 파일/폴더 전부를 한 압축 화면에 넣는다 (자동 실행 안 함).
                open_new_window(&app, Some(request), true);
            } else {
                for (i, f) in request.files.into_iter().enumerate() {
                    open_new_window(
                        &app,
                        Some(LaunchRequest {
                            mode: "extract".into(),
                            format: String::new(),
                            files: vec![f],
                        }),
                        i == 0,
                    );
                }
            }
        }
        None => {
            if let Ok(mut guard) = INITIAL_REQUEST.lock() {
                *guard = Some(request);
            }
        }
    }
}

/// 첫 인스턴스면 true. 이미 떠 있으면 그쪽에 파일 경로를 보내고 false
/// (호출 쪽은 그대로 종료). 소켓을 못 만들면 그냥 실행한다.
#[cfg(unix)]
fn acquire_single_instance(request: &LaunchRequest) -> bool {
    use std::os::unix::net::{UnixListener, UnixStream};
    let path = single_instance_socket();
    // 살아 있는 첫 인스턴스가 있으면 경로를 보내고 끝낸다.
    if let Ok(mut stream) = UnixStream::connect(&path) {
        let msg = serde_json::to_string(request).unwrap_or_else(|_| "{}".into());
        let _ = stream.write_all(msg.as_bytes());
        return false;
    }
    // 죽은 소켓 파일이면 치우고 바인드한다.
    let _ = std::fs::remove_file(&path);
    match UnixListener::bind(&path) {
        Ok(listener) => {
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { continue };
                    let mut buf = String::new();
                    let _ = stream.read_to_string(&mut buf);
                    // 새 형식은 JSON 한 덩어리, 옛 형식(show + 경로 줄)도 읽는다.
                    let request = serde_json::from_str::<LaunchRequest>(&buf).unwrap_or_else(|_| {
                        let files: Vec<String> = buf
                            .lines()
                            .skip(1)
                            .filter(|l| !l.is_empty())
                            .map(|l| l.to_string())
                            .collect();
                        LaunchRequest { mode: "extract".into(), format: String::new(), files }
                    });
                    deliver_request(request);
                }
            });
            true
        }
        Err(_) => true,
    }
}

#[cfg(not(unix))]
fn acquire_single_instance(_request: &LaunchRequest) -> bool {
    true
}

async fn blocking<T, F>(f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn open_archive(path: String, password: Option<String>) -> Result<zipcore::ArchiveInfo, String> {
    blocking(move || zipcore::list_with_password(&expand(&path), &password.unwrap_or_default())).await
}

/// 지금 도는 압축/풀기 작업 (팝업 취소 버튼이 이걸 취소한다).
static CURRENT_JOB: Mutex<Option<Arc<zipcore::JobControl>>> = Mutex::new(None);

fn start_job(app: tauri::AppHandle) -> Arc<zipcore::JobControl> {
    let job = zipcore::JobControl::new(move |progress| {
        let _ = app.emit("job-progress", progress);
    });
    if let Ok(mut guard) = CURRENT_JOB.lock() { *guard = Some(job.clone()); }
    job
}
fn end_job(job: &Arc<zipcore::JobControl>) {
    if let Ok(mut guard) = CURRENT_JOB.lock() {
        if guard.as_ref().map(|g| Arc::ptr_eq(g, job)).unwrap_or(false) { *guard = None; }
    }
}

#[tauri::command]
fn cancel_job() {
    if let Ok(guard) = CURRENT_JOB.lock() {
        if let Some(job) = guard.as_ref() { job.cancel(); }
    }
}

#[tauri::command]
async fn extract_to(
    app: tauri::AppHandle,
    archive: String,
    selected: Option<Vec<String>>,
    dest: String,
    policy: Option<String>,
    password: Option<String>,
) -> Result<zipcore::ExtractResult, String> {
    let job = start_job(app);
    let job2 = job.clone();
    let result = blocking(move || {
        let pw = password.unwrap_or_default();
        let pol = policy.unwrap_or_default();
        if pol.is_empty() || pol == "overwrite" {
            if pw.is_empty() {
                zipcore::extract_smart_with_progress(&expand(&archive), selected, &expand(&dest), Some(job2))
            } else {
                // 암호는 zip(AES-256)과 7z/rar 등 외부 형식에만 쓰이고,
                // 선택 항목·폴더 벗기기도 그대로 적용된다.
                zipcore::extract_with_password(&expand(&archive), selected, &expand(&dest), &pw)
            }
        } else {
            zipcore::extract_with_policy_password(&expand(&archive), selected, &expand(&dest), &pol, &pw)
        }
    }).await;
    end_job(&job);
    result
}

#[tauri::command]
async fn create_archive(
    app: tauri::AppHandle,
    dest: String,
    inputs: Vec<String>,
    options: Option<zipcore::CreateOptions>,
) -> Result<zipcore::ExtractResult, String> {
    let job = start_job(app);
    let job2 = job.clone();
    let result = blocking(move || {
        let inputs: Vec<PathBuf> = inputs.iter().map(|s| expand(s)).collect();
        let opts = options.unwrap_or_default();
        zipcore::set_thread_override(opts.threads);
        zipcore::create_with_options(&expand(&dest), &inputs, Some(job2), opts)
    })
    .await;
    end_job(&job);
    result
}

#[tauri::command]
async fn add_files(archive: String, inputs: Vec<String>) -> Result<zipcore::ArchiveInfo, String> {
    blocking(move || {
        let inputs: Vec<PathBuf> = inputs.iter().map(|s| expand(s)).collect();
        zipcore::add_files(&expand(&archive), &inputs)
    })
    .await
}

#[tauri::command]
async fn delete_entries(
    archive: String,
    names: Vec<String>,
) -> Result<zipcore::ArchiveInfo, String> {
    blocking(move || zipcore::delete_entries(&expand(&archive), &names)).await
}

#[tauri::command]
async fn test_archive(path: String) -> Result<String, String> {
    blocking(move || zipcore::test_archive(&expand(&path))).await
}


#[tauri::command]
async fn extract_conflicts(archive: String, selected: Option<Vec<String>>, dest: String) -> Result<Vec<zipcore::Conflict>, String> {
    blocking(move || zipcore::extract_conflicts(&expand(&archive), selected, &expand(&dest))).await
}
#[tauri::command]
async fn checksum_manifest(path: String) -> Result<Vec<zipcore::ChecksumLine>, String> {
    blocking(move || zipcore::checksum_manifest(&expand(&path))).await
}
#[tauri::command]
async fn preview_entry(archive: String, name: String) -> Result<zipcore::Preview, String> {
    blocking(move || zipcore::preview_entry(&expand(&archive), &name)).await
}
#[tauri::command]
async fn rename_entry(archive: String, old: String, new: String) -> Result<zipcore::ArchiveInfo, String> {
    blocking(move || zipcore::rename_entry(&expand(&archive), &old, &new)).await
}
#[tauri::command]
async fn zip_comment(archive: String) -> Result<String, String> {
    blocking(move || zipcore::zip_comment(&expand(&archive))).await
}
#[tauri::command]
async fn set_zip_comment(archive: String, comment: String) -> Result<zipcore::ArchiveInfo, String> {
    blocking(move || zipcore::set_zip_comment(&expand(&archive), &comment)).await
}
#[tauri::command]
async fn convert_format(src: String, dest: String, options: Option<zipcore::CreateOptions>) -> Result<zipcore::ExtractResult, String> {
    blocking(move || zipcore::convert_format(&expand(&src), &expand(&dest), options.unwrap_or_default())).await
}
#[tauri::command]
async fn repair_zip(src: String, dest: String) -> Result<zipcore::ExtractResult, String> {
    blocking(move || zipcore::repair_zip(&expand(&src), &expand(&dest))).await
}
#[tauri::command]
async fn split_join(first: String, dest: String) -> Result<zipcore::ExtractResult, String> {
    blocking(move || zipcore::join_parts(&expand(&first), &expand(&dest))).await
}
#[tauri::command]
async fn split_file(src: String, part_bytes: u64) -> Result<Vec<String>, String> {
    blocking(move || zipcore::split_file(&expand(&src), part_bytes)).await
}
#[tauri::command]
async fn missing_parts(path: String) -> Result<Vec<String>, String> {
    blocking(move || Ok(zipcore::missing_parts(&expand(&path)))).await
}
#[tauri::command]
async fn search_contents(archive: String, query: String) -> Result<Vec<String>, String> {
    blocking(move || zipcore::search_contents(&expand(&archive), &query)).await
}
#[tauri::command]
async fn find_duplicates(archive: String) -> Result<Vec<Vec<String>>, String> {
    blocking(move || zipcore::find_duplicates(&expand(&archive))).await
}
#[tauri::command]
async fn bomb_report(path: String) -> Result<zipcore::BombReport, String> {
    blocking(move || {
        let p = expand(&path);
        let info = zipcore::list(&p)?;
        Ok(zipcore::bomb_report(&info, zipcore::archive_bytes(&p)))
    }).await
}
#[tauri::command]
fn keyring_store(password: String) -> Result<(), String> {
    // secret-tool(gnome-keyring/kwallet 호환)이 있을 때만 선택 저장. 인자 배열로 전달.
    let mut cmd = std::process::Command::new("secret-tool");
    cmd.args(["store", "--label=OMA-Zip", "service", "omazip", "account", "archive"]);
    cmd.stdin(std::process::Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("키링 도구(secret-tool)가 없어요: {e}"))?;
    if let Some(stdin) = child.stdin.as_mut() {
        use std::io::Write as _;
        stdin.write_all(password.as_bytes()).map_err(|e| e.to_string())?;
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err("키링 저장 실패".into()) }
}
#[tauri::command]
fn keyring_load() -> Result<String, String> {
    let out = std::process::Command::new("secret-tool")
        .args(["lookup", "service", "omazip", "account", "archive"])
        .output().map_err(|e| format!("키링 도구(secret-tool)가 없어요: {e}"))?;
    if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string()) }
    else { Err("키링에 저장된 암호가 없어요".into()) }
}
#[tauri::command]
fn notify_done(title: String, body: String) -> Result<(), String> {
    let _ = std::process::Command::new("notify-send").arg("--").arg(&title).arg(&body).spawn();
    Ok(())
}

#[derive(Serialize)]
struct DirEntry {
    name: String,
    path: String,
    is_dir: bool,
    is_archive: bool,
    size: u64,
}

#[derive(Serialize)]
struct DirListing {
    path: String,
    parent: Option<String>,
    entries: Vec<DirEntry>,
}

/// 폴더 선택 창용 목록 (폴더 먼저, 그다음 파일)
#[tauri::command]
fn list_dir(path: String) -> Result<DirListing, String> {
    let dir = if path.trim().is_empty() {
        home()
    } else {
        expand(&path)
    };
    // 아직 없는 새 폴더 경로로 찾아보기를 열면, 가장 가까운 기존 상위 폴더부터 보여준다.
    let mut dir = dir;
    while !dir.is_dir() {
        match dir.parent() {
            Some(parent) => dir = parent.to_path_buf(),
            None => { dir = home(); break; }
        }
    }
    let dir = dir.canonicalize().unwrap_or(dir);
    let mut entries = Vec::new();
    for e in std::fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let e = e.map_err(|e| e.to_string())?;
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let ft = e.file_type().map_err(|e| e.to_string())?;
        entries.push(DirEntry {
            is_archive: !ft.is_dir() && zipcore::is_archive_name(&name),
            size: e.metadata().map(|m| m.len()).unwrap_or(0),
            name,
            path: e.path().to_string_lossy().into_owned(),
            is_dir: ft.is_dir(),
        });
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(DirListing {
        parent: dir.parent().map(|p| p.to_string_lossy().into_owned()),
        path: dir.to_string_lossy().into_owned(),
        entries,
    })
}

#[tauri::command]
fn make_dir(path: String) -> Result<(), String> {
    std::fs::create_dir_all(expand(&path)).map_err(|e| e.to_string())
}

/// 파일관리자/기본 프로그램으로 열기
#[tauri::command]
fn open_external(path: String) -> Result<(), String> {
    let mut cmd = std::process::Command::new("xdg-open");
    clean_child_env(&mut cmd);
    cmd.arg(expand(&path))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// 압축 안 파일을 임시 폴더에 풀어 기본 프로그램으로 열기 (더블클릭)
#[tauri::command]
async fn open_entry(archive: String, name: String) -> Result<String, String> {
    let dest = std::env::temp_dir().join("bufflozip-open");
    let name2 = name.clone();
    blocking(move || {
        zipcore::extract(&expand(&archive), Some(vec![name2.clone()]), &dest)?;
        let rel = zipcore::safe_rel(&name2).ok_or("잘못된 경로")?;
        let p = dest.join(rel);
        let mut cmd = std::process::Command::new("xdg-open");
        clean_child_env(&mut cmd);
        cmd.arg(&p)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(p.to_string_lossy().into_owned())
    })
    .await
}

/// 오래된 드래그 임시 폴더 정리 (1시간 지난 것만, 복사 중일 수 있어 바로 안 지운다)
fn cleanup_old_drag_dirs() {
    let tmp = std::env::temp_dir();
    let Ok(entries) = std::fs::read_dir(&tmp) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !name.starts_with("bufflozip-drag-") {
            continue;
        }
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .map(|t| t.elapsed().map(|d| d.as_secs() > 3600).unwrap_or(false))
            .unwrap_or(false);
        if old {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// 선택 항목을 임시 폴더에 미리 풀어 파일 경로 목록을 돌려준다.
/// 드래그를 시작할 때 추출까지 하면 창 밖으로 나간 뒤에야 시작돼
/// Dolphin 같은 파일관리자가 받지 못하므로, 끌기 시작할 때 미리 준비한다.
#[tauri::command]
async fn prepare_drag_out(archive: String, selected: Vec<String>) -> Result<Vec<String>, String> {
    blocking(move || {
        cleanup_old_drag_dirs();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dest =
            std::env::temp_dir().join(format!("bufflozip-drag-{}-{stamp}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dest);
        // 중복 폴더 방지 풀기: 루트 폴더 하나를 끌면 그 폴더가 아니라
        // 내용물들을 직접 전달한다. 탐색기에 놓으면 대상 폴더 안에 바로 들어가
        // "폴더 합치기" 팝업이 겹겹이 뜨지 않는다.
        zipcore::extract_smart(&expand(&archive), Some(selected.clone()), &dest)?;
        // 임시 폴더 최상위 항목들을 전달한다 (부모-자식 중복 없이 한 번씩만).
        let mut paths: Vec<String> = Vec::new();
        let mut tops: Vec<PathBuf> = std::fs::read_dir(&dest)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.path())
            .collect();
        tops.sort();
        for p in tops {
            let text = p.to_string_lossy().into_owned();
            if !paths.contains(&text) {
                paths.push(text);
            }
        }
        if paths.is_empty() {
            return Err("꺼낼 파일이 없습니다".into());
        }
        Ok(paths)
    })
    .await
}

/// 준비된 임시 파일들로 파일관리자 드래그를 "예약"한다.
///
/// Wayland(KDE Plasma 기본)에서는 Tauri 명령(=이벤트 디스패치 밖)에서
/// gtk_drag_begin을 부르면 마우스 그랩 시리얼이 없어 컴포지터가 드래그
/// 요청을 버린다. 그래서 여기서 바로 시작하지 않고 예약만 해 두고,
/// WebKitWebView의 motion-notify-event 핸들러(=이벤트 디스패치 안)에서
/// 버튼이 눌린 채 누른 지점에서 8px 넘게 움직였을 때 실제로 시작한다.
/// 예약은 mousedown 시점에 미리 걸어 두므로 빠르게 끌어도 시작 기회를
/// 놓치지 않는다. 창 안에 다시 놓으면 tauri://drag-drop으로 돌아와
/// 슬롯/북마크 처리를 한다.
#[cfg(target_os = "linux")]
struct ArmedDrag {
    files: Vec<PathBuf>,
    /// Dolphin(KDE)이 직접 추출을 요청할 때 쓸 원본 압축/선택 항목.
    /// 임시 파일을 복사하게 하면 Dolphin이 중복 덮어쓰기를 묻기 때문에,
    /// Ark와 같은 DndExtract 방식으로 대상 폴더를 받아 우리가 직접 푼다.
    archive: String,
    selected: Vec<String>,
    armed_at: std::time::Instant,
    app: tauri::AppHandle,
    /// 드래그를 시작한 창 라벨. 이벤트를 그 창에만 보낸다 (창 여러 개).
    window_label: String,
    /// 누른 지점 (JS clientX/Y). 여기서 8px 넘게 움직여야 시작한다.
    press_x: f64,
    press_y: f64,
    /// JS가 발급한 드래그 번호. 늦게 도착한 disarm이 다음 드래그의
    /// 예약을 지우지 않게 맞을 때만 취소한다.
    id: u64,
}

#[cfg(target_os = "linux")]
static ARMED_DRAG: Mutex<Option<ArmedDrag>> = Mutex::new(None);
/// 지금(또는 방금 끝난) 드래그의 파일 목록. drag-data-get 핸들러는
/// 위젯에 한 번만 영구 설치하고 이 목록을 읽는다. 받는 쪽이 드롭 뒤에
/// 데이터를 요청할 수 있어 drag-end에서 목록/핸들러를 치우지 않는다.
#[cfg(target_os = "linux")]
static DRAG_FILES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
#[cfg(target_os = "linux")]
static DRAG_HANDLERS_INSTALLED: Mutex<Option<std::collections::HashSet<String>>> =
    Mutex::new(None);

/// KDE DndExtract (Ark 호환) 직접 추출용 상태.
/// Dolphin·Plasma 바탕화면은 이 두 MIME 타입이 있으면 임시 파일 복사가
/// 아니라 D-Bus로 대상 폴더를 알려 주고, 우리가 그 폴더에 직접 풀어
/// 덮어쓴다. 그래서 Dolphin 중복 덮어쓰기 팝업이 뜨지 않는다.
///
/// v10: KDE 세션에서는 text/uri-list를 아예 제공하지 않는다. v11은
/// 그 판정/등록이 실패해 복사 방식으로 떨어지면 상태바에 이유까지
/// 표시한다 (v10은 경고가 "드래그 시작됨"에 덮여 안 보였다). v9처럼
/// DndExtract와 uri-list를 둘 다 주면 Dolphin이 uri-list 복사를 먼저
/// 골라 중복 덮어쓰기 팝업이 그대로 떴다. KDE에서는 DndExtract만
/// 남겨 Dolphin이 복사 경로를 고를 수 없게 한다 (Wayland/X11 공통).
/// KDE가 아닌 환경에서는 기존 text/uri-list 복사를 fallback으로 유지한다.
#[cfg(target_os = "linux")]
const DND_EXTRACT_SERVICE_MIME: &str = "application/x-kde-ark-dndextract-service";
#[cfg(target_os = "linux")]
const DND_EXTRACT_PATH_MIME: &str = "application/x-kde-ark-dndextract-path";
#[cfg(target_os = "linux")]
const DND_EXTRACT_OBJECT_PATH: &str = "/DndExtract/1";
#[cfg(target_os = "linux")]
const DND_EXTRACT_INFO_SERVICE: u32 = 1;
#[cfg(target_os = "linux")]
const DND_EXTRACT_INFO_PATH: u32 = 2;
/// 창 안 슬롯/북마크에 다시 놓기 전용 MIME. uri-list를 빼면 우리 창도
/// 드롭을 받지 못하므로, SAME_APP|SAME_WIDGET로 제한한 전용 타입으로
/// 창 안 드롭만 살린다. Dolphin 등 다른 앱은 이 타입을 모르므로
/// 복사 경로로 고를 수 없다.
#[cfg(target_os = "linux")]
const INTERNAL_DRAG_MIME: &str = "application/x-bufflozip-internal-drag";
#[cfg(target_os = "linux")]
const INTERNAL_DRAG_INFO: u32 = 100;
/// 지금 드래그에서 text/uri-list를 제공 중인지. drag-data-get 영구
/// 핸들러가 KDE 모드에서 uri 요청이 와도 응대하지 않게 막는다.
#[cfg(target_os = "linux")]
static DRAG_OFFER_URI_LIST: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);

/// KDE 세션인지 환경 변수로 판정한다. 순수 함수로 분리해 테스트한다.
#[cfg(target_os = "linux")]
fn is_kde_session_env(get: impl Fn(&str) -> Option<String>) -> bool {
    if let Some(desktop) = get("XDG_CURRENT_DESKTOP") {
        if desktop
            .split(':')
            .any(|part| part.trim().eq_ignore_ascii_case("KDE"))
        {
            return true;
        }
    }
    // AppImage/런처 경유로 XDG_CURRENT_DESKTOP가 비어도 KDE 세션
    // 변수들은 남아 있는 경우가 많다. 하나라도 있으면 KDE로 본다.
    for key in ["KDE_FULL_SESSION", "KDE_SESSION_VERSION", "KDE_SESSION_UID"] {
        if get(key).is_some_and(|v| !v.trim().is_empty()) {
            return true;
        }
    }
    for key in ["XDG_SESSION_DESKTOP", "DESKTOP_SESSION"] {
        if let Some(session) = get(key) {
            let session = session.to_ascii_lowercase();
            if session.contains("plasma") || session.contains("kde") {
                return true;
            }
        }
    }
    false
}

#[cfg(target_os = "linux")]
fn is_kde_session() -> bool {
    is_kde_session_env(|key| std::env::var(key).ok())
}

#[cfg(target_os = "linux")]
struct PendingExtract {
    archive: String,
    selected: Vec<String>,
    app: tauri::AppHandle,
    window_label: String,
}

/// 지금 끌고 있는 선택 항목 (D-Bus extractSelectedFilesTo가 읽는다).
#[cfg(target_os = "linux")]
static PENDING_EXTRACT: Mutex<Option<PendingExtract>> = Mutex::new(None);
/// 세션 버스 고유 이름 (예: :1.234). 드래그 데이터로 Dolphin에 전달한다.
#[cfg(target_os = "linux")]
static DND_EXTRACT_SERVICE_NAME: Mutex<Option<String>> = Mutex::new(None);
/// D-Bus 연결을 살려 두기 위한 보관 (연결이 닫히면 객체 등록도 사라진다).
#[cfg(target_os = "linux")]
static DND_EXTRACT_CONNECTION: Mutex<Option<gtk::gio::DBusConnection>> = Mutex::new(None);

/// Dolphin이 알려 준 대상 (로컬 경로 또는 file:// URL)을 실제 경로로 바꾼다.
#[cfg(target_os = "linux")]
fn parse_drop_destination(raw: &str) -> Result<PathBuf, String> {
    let text = raw.trim();
    if text.is_empty() {
        return Err("대상 폴더가 비어 있습니다".into());
    }
    if let Some(rest) = text.strip_prefix("file://") {
        // file:///home/z/bin 또는 file://localhost/home/z/bin
        let path_part = if let Some(p) = rest.strip_prefix("localhost") {
            p
        } else if rest.starts_with('/') {
            rest
        } else {
            return Err(format!("로컬 폴더가 아닙니다: {text}"));
        };
        // 퍼센트 디코딩 (한글 폴더명 등)
        let bytes = path_part.as_bytes();
        let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' && i + 2 < bytes.len() {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
            out.push(bytes[i]);
            i += 1;
        }
        use std::os::unix::ffi::OsStringExt;
        return Ok(PathBuf::from(std::ffi::OsString::from_vec(out)));
    }
    if text.contains("://") {
        return Err(format!("로컬 폴더가 아닙니다: {text}"));
    }
    Ok(expand(text))
}

/// DndExtract D-Bus 객체를 한 번 등록하고 고유 서비스 이름을 돌려준다.
/// v11: 실패하면 이유를 그대로 돌려준다. v10은 실패를 None으로 뭉개고
/// 상태바 경고가 곧바로 "드래그 시작됨"에 덮여서, 복사 방식으로
/// 떨어진 사실 자체를 사용자가 볼 수 없었다.
#[cfg(target_os = "linux")]
fn ensure_dnd_extract_service() -> Result<String, String> {
    if let Ok(guard) = DND_EXTRACT_SERVICE_NAME.lock() {
        if let Some(name) = guard.as_ref() {
            return Ok(name.clone());
        }
    }
    let connection =
        gtk::gio::bus_get_sync(gtk::gio::BusType::Session, None::<&gtk::gio::Cancellable>)
            .map_err(|e| format!("세션 버스 연결 실패: {e}"))?;
    let unique = connection
        .unique_name()
        .ok_or_else(|| "세션 버스 고유 이름이 없습니다".to_string())?
        .to_string();
    const XML: &str = "<node>\
        <interface name='org.kde.ark.DndExtract'>\
        <method name='extractSelectedFilesTo'>\
        <arg type='s' name='localPath' direction='in'/>\
        </method></interface></node>";
    let interface_info = gtk::gio::DBusNodeInfo::for_xml(XML)
        .map_err(|e| format!("D-Bus 인터페이스 XML 실패: {e}"))?
        .lookup_interface("org.kde.ark.DndExtract")
        .ok_or_else(|| "D-Bus 인터페이스를 찾지 못했습니다".to_string())?;
    connection
        .register_object(DND_EXTRACT_OBJECT_PATH, &interface_info)
        .method_call(
            |_connection, _sender, _path, _interface, method, parameters, invocation| {
                if method != "extractSelectedFilesTo" {
                    invocation.return_gerror(gtk::glib::Error::new(
                        gtk::gio::IOErrorEnum::NotSupported,
                        "지원하지 않는 메서드",
                    ));
                    return;
                }
                let dest_raw: String = parameters.child_get(0);
                let pending = PENDING_EXTRACT.lock().ok().and_then(|mut g| g.take());
                let Some(pending) = pending else {
                    invocation.return_gerror(gtk::glib::Error::new(
                        gtk::gio::IOErrorEnum::Failed,
                        "끌고 있는 파일이 없습니다",
                    ));
                    return;
                };
                let dest = match parse_drop_destination(&dest_raw) {
                    Ok(d) => d,
                    Err(e) => {
                        let _ = pending.app.emit_to(pending.window_label.as_str(), "drag-extract-failed", e.clone());
                        invocation.return_gerror(gtk::glib::Error::new(
                            gtk::gio::IOErrorEnum::Failed,
                            &e,
                        ));
                        return;
                    }
                };
                // Ark처럼 바로 응답하고 추출은 뒤에서 한다. 묻지 않고
                // 덮어쓰는 extract_smart를 쓰므로 중복 팝업이 없다.
                invocation.return_value(None);
                let app = pending.app;
                let window_label = pending.window_label;
                std::thread::spawn(move || {
                    let dest_text = dest.to_string_lossy().into_owned();
                    match zipcore::extract_smart(
                        &expand(&pending.archive),
                        Some(pending.selected),
                        &dest,
                    ) {
                        Ok(_) => {
                            let _ = app.emit_to(window_label.as_str(), "drag-extract-done", dest_text);
                        }
                        Err(e) => {
                            let _ = app.emit_to(window_label.as_str(), "drag-extract-failed", e);
                        }
                    }
                });
            },
        )
        .build()
        .map_err(|e| format!("D-Bus 객체 등록 실패: {e}"))?;
    if let Ok(mut guard) = DND_EXTRACT_CONNECTION.lock() {
        *guard = Some(connection);
    }
    if let Ok(mut guard) = DND_EXTRACT_SERVICE_NAME.lock() {
        *guard = Some(unique.clone());
    }
    Ok(unique)
}

#[cfg(target_os = "linux")]
fn begin_gtk_drag(
    widget: &impl gtk::prelude::IsA<gtk::Widget>,
    event: &gtk::gdk::EventMotion,
    armed: ArmedDrag,
) {
    use gtk::prelude::*;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    let files = armed.files;
    let app = armed.app;
    let window_label = armed.window_label.clone();
    let drag_id = armed.id;
    // drag-data-get(영구 핸들러)이 읽을 파일 목록을 먼저 넣어 둔다.
    if let Ok(mut guard) = DRAG_FILES.lock() {
        *guard = files;
    }
    // KDE 직접 추출(DndExtract) 준비: Dolphin이 대상 폴더를 알려 주면
    // 임시 파일 복사가 아니라 원본에서 그 폴더로 직접 풀어 덮어쓴다.
    let dnd_result = ensure_dnd_extract_service();
    let dnd_service = dnd_result.as_ref().ok().cloned();
    if dnd_service.is_some() {
        if let Ok(mut guard) = PENDING_EXTRACT.lock() {
            *guard = Some(PendingExtract {
                archive: armed.archive,
                selected: armed.selected,
                app: app.clone(),
                window_label: armed.window_label.clone(),
            });
        }
    }
    // COPY만 제공하면 Wayland에서 받는 쪽이 거부할 수 있어 MOVE도 함께
    // 제공한다 (어느 쪽으로 받을지는 받는 쪽이 고른다).
    let actions = gtk::gdk::DragAction::COPY | gtk::gdk::DragAction::MOVE;
    // v10 핵심: KDE에서는 uri-list를 제공하지 않는다. 둘 다 주면
    // Dolphin이 uri-list 복사를 골라 중복 팝업이 뜬다 (v9 실측).
    // DndExtract 등록에 실패한 경우에만 복사 fallback을 남긴다 —
    // 그때는 팝업이 뜰 수 있음을 상태바로 알린다.
    let kde = is_kde_session();
    // 직접 추출 모드: KDE이고 DndExtract 등록까지 됐을 때만 uri-list를 뺀다.
    let direct = kde && dnd_service.is_some();
    let offer_uri_list = !direct;
    DRAG_OFFER_URI_LIST.store(offer_uri_list, std::sync::atomic::Ordering::SeqCst);
    // v11: 모드와 실패 이유를 drag-out-started에 실어 보낸다. v10은
    // 실패 경고를 먼저 보내고 "드래그 시작됨"이 그걸 덮어써서, 복사
    // 방식으로 떨어져도 상태바에는 아무 표시가 없었다.
    let drag_mode_reason = if direct {
        String::new()
    } else if !kde {
        "KDE 세션으로 판정되지 않음".to_string()
    } else {
        match &dnd_result {
            Err(e) => e.clone(),
            Ok(_) => String::new(),
        }
    };
    let mut targets: Vec<gtk::TargetEntry> = Vec::new();
    if dnd_service.is_some() {
        // 다른 앱(Dolphin) 전용이라고 명시한다. 빈 플래그면 창 안
        // 드롭 대상 찾기에도 섞일 수 있다.
        let other = gtk::TargetFlags::OTHER_APP | gtk::TargetFlags::OTHER_WIDGET;
        targets.push(gtk::TargetEntry::new(
            DND_EXTRACT_SERVICE_MIME,
            other,
            DND_EXTRACT_INFO_SERVICE,
        ));
        targets.push(gtk::TargetEntry::new(
            DND_EXTRACT_PATH_MIME,
            other,
            DND_EXTRACT_INFO_PATH,
        ));
    }
    // 창 안 슬롯/북마크 드롭 전용 (같은 앱·같은 위젯에서만 선택됨).
    targets.push(gtk::TargetEntry::new(
        INTERNAL_DRAG_MIME,
        gtk::TargetFlags::SAME_APP | gtk::TargetFlags::SAME_WIDGET,
        INTERNAL_DRAG_INFO,
    ));
    widget.drag_source_set(gtk::gdk::ModifierType::BUTTON1_MASK, &targets, actions);
    if offer_uri_list {
        widget.drag_source_add_uri_targets();
    }
    // 드래그 아이콘 (없어도 드래그 자체는 된다)
    {
        let loader = gtk::gdk_pixbuf::PixbufLoader::new();
        if loader.write(include_bytes!("../icons/128x128.png")).is_ok() && loader.close().is_ok() {
            if let Some(icon) = loader.pixbuf() {
                widget.drag_source_set_icon_pixbuf(&icon);
            }
        }
    }
    // drag-end 핸들러만 이번 드래그용으로 붙였다가 끝나면 뗀다.
    // drag-data-get은 영구 핸들러라 여기서 건드리지 않는다 (드롭 뒤
    // 데이터 요청에도 응대해야 한다). 소스 unset은 유지한다 — 안 하면
    // 이후 일반 드래그에서 GTK가 멋대로 드래그를 시작한다.
    let end_id: Rc<RefCell<Option<gtk::glib::SignalHandlerId>>> = Rc::new(RefCell::new(None));
    let dropped = Rc::new(Cell::new(false));
    let end_id2 = end_id.clone();
    let end_dropped = dropped.clone();
    let end_app = app.clone();
    let end_label = window_label.clone();
    *end_id.borrow_mut() = Some(widget.connect_drag_end(move |widget, _| {
        if let Some(id) = end_id2.borrow_mut().take() {
            widget.disconnect(id);
        }
        widget.drag_source_unset();
        let _ = end_app.emit_to(
            end_label.as_str(),
            "drag-out-done",
            serde_json::json!({ "dropped": end_dropped.get(), "direct": direct }),
        );
    }));
    let cleanup = |widget: &gtk::Widget| {
        if let Some(id) = end_id.borrow_mut().take() {
            widget.disconnect(id);
        }
        widget.drag_source_unset();
    };

    let Some(target_list) = widget.drag_source_get_target_list() else {
        cleanup(widget.upcast_ref());
        let _ = app.emit_to(window_label.as_str(), "drag-out-failed", drag_id);
        return;
    };
    let (x, y) = event.position();
    // 이벤트를 그대로 넘겨야 Wayland 그랩 시리얼이 살아 있다.
    match widget.drag_begin_with_coordinates(
        &target_list,
        actions,
        1,
        Some(&**event),
        x as i32,
        y as i32,
    ) {
        Some(context) => {
            let drop_flag = dropped.clone();
            context.connect_drop_performed(move |_, _| {
                drop_flag.set(true);
            });
            let _ = app.emit_to(
                window_label.as_str(),
                "drag-out-started",
                serde_json::json!({
                    "id": drag_id,
                    "direct": direct,
                    "reason": drag_mode_reason,
                }),
            );
        }
        None => {
            cleanup(widget.upcast_ref());
            let _ = app.emit_to(window_label.as_str(), "drag-out-failed", drag_id);
        }
    }
}

/// 드래그용 GTK 핸들러를 웹뷰에 한 번만 설치한다.
/// - motion: 예약이 있고 버튼이 눌린 채 누른 지점에서 8px 넘게 움직였을
///   때만 예약을 소진해 드래그를 시작한다. 그 외 움직임(버튼 안 눌림,
///   임계거리 이내)에서는 예약을 버리지 않고 유지한다. 버튼을 놓친 채
///   15초가 지나면 만료시켜 치운다 (버튼을 누르고 있는 동안은 만료 없음).
/// - drag-data-get: 영구 설치. 정적 파일 목록(DRAG_FILES)을 읽어 응대하므로
///   받는 쪽이 드롭 뒤에 데이터를 요청해도 답할 수 있다.
/// - button press/release: 새 클릭이 시작되거나 버튼을 놓으면 남은 예약을
///   치운다 (JS disarm이 늦거나 놓쳐도 낡은 예약이 다음 드래그를 가로채지 않게).
#[cfg(target_os = "linux")]
fn install_drag_handlers(window: &tauri::WebviewWindow) -> Result<(), String> {
    // 창마다 한 번씩 설치한다. 전역 1회로 막으면 두 번째 창에서는
    // 드래그 꺼내기가 아예 안 된다.
    let label = window.label().to_string();
    {
        let mut guard = DRAG_HANDLERS_INSTALLED.lock().map_err(|e| e.to_string())?;
        let installed = guard.get_or_insert_with(std::collections::HashSet::new);
        if !installed.insert(label.clone()) {
            return Ok(());
        }
    }
    let app = window.app_handle().clone();
    let drop_label = label.clone();
    let result = window.with_webview(move |wv| {
        use gtk::prelude::*;
        let view = wv.inner();
        // 창 안 드롭 전용 타입을 받는 쪽 목록에도 추가한다. 기존
        // (WebKit) 목록 뒤에 붙이므로 외부 파일 uri-list 드롭은 그대로다.
        if let Some(target_list) = view.drag_dest_get_target_list() {
            target_list.add(
                &gtk::gdk::Atom::intern(INTERNAL_DRAG_MIME),
                (gtk::TargetFlags::SAME_APP | gtk::TargetFlags::SAME_WIDGET).bits(),
                INTERNAL_DRAG_INFO,
            );
            view.drag_dest_set_target_list(Some(&target_list));
        }
        // 우리 내부 드래그가 창 위를 지날 때만 드롭을 허용한다.
        view.connect_drag_motion(|_, context, _, _, time| {
            let internal = context
                .list_targets()
                .iter()
                .any(|atom| atom.name().as_str() == INTERNAL_DRAG_MIME);
            if internal {
                context.drag_status(gtk::gdk::DragAction::COPY, time);
                true
            } else {
                false
            }
        });
        // 창 안에 놓으면 좌표를 JS로 보내 슬롯/북마크에 풀게 한다.
        // (KDE 모드에서는 uri-list가 없어 tauri://drag-drop이 오지 않는다.)
        view.connect_drag_drop(move |_, context, x, y, time| {
            let internal = context
                .list_targets()
                .iter()
                .any(|atom| atom.name().as_str() == INTERNAL_DRAG_MIME);
            if !internal {
                return false;
            }
            context.drop_finish(true, time);
            let _ = app.emit_to(drop_label.as_str(), "drag-internal-drop", serde_json::json!({ "x": x, "y": y }));
            true
        });
        view.connect_motion_notify_event(|widget, event| {
            let button_down = event.state().contains(gtk::gdk::ModifierType::BUTTON1_MASK);
            let (x, y) = event.position();
            let armed = {
                let Ok(mut guard) = ARMED_DRAG.lock() else {
                    return gtk::glib::Propagation::Proceed;
                };
                match guard.as_mut() {
                    None => None,
                    Some(armed) if button_down => {
                        let dist = (x - armed.press_x).hypot(y - armed.press_y);
                        if dist > 8.0 {
                            guard.take()
                        } else {
                            // 아직 임계거리 이내: 예약 유지. 누르고 있는
                            // 동안은 만료 시계를 미뤄 둔다.
                            armed.armed_at = std::time::Instant::now();
                            None
                        }
                    }
                    Some(armed) => {
                        // 버튼이 안 눌린 움직임에서는 예약을 버리지 않는다.
                        // 놓친 예약만 15초 뒤 만료시켜 치운다.
                        if armed.armed_at.elapsed() >= std::time::Duration::from_secs(15) {
                            *guard = None;
                        }
                        None
                    }
                }
            };
            if let Some(armed) = armed {
                begin_gtk_drag(widget, event, armed);
                // 이 움직임은 드래그 시작에 썼으니 웹뷰로 넘기지 않는다.
                return gtk::glib::Propagation::Stop;
            }
            gtk::glib::Propagation::Proceed
        });
        view.connect_drag_data_get(|_, _, data, info, _| {
            // v11: info 번호만이 아니라 타깃 이름으로도 맞춘다. WebKit이
            // 자기 드래그 타깃을 섞으면 info가 어긋날 수 있어도 이름은
            // 받는 쪽이 요청한 MIME 그대로다.
            let target_name = data.target().name().to_string();
            // 창 안 드롭 전용 타입: 실제 데이터는 JS가 이미 알고 있다.
            if info == INTERNAL_DRAG_INFO || target_name == INTERNAL_DRAG_MIME {
                data.set(&data.target(), 8, b"bufflozip-internal");
                return;
            }
            // KDE 직접 추출 요청: 서비스 이름 / 객체 경로를 돌려준다.
            if info == DND_EXTRACT_INFO_SERVICE
                || info == DND_EXTRACT_INFO_PATH
                || target_name == DND_EXTRACT_SERVICE_MIME
                || target_name == DND_EXTRACT_PATH_MIME
            {
                let text = if info == DND_EXTRACT_INFO_SERVICE
                    || target_name == DND_EXTRACT_SERVICE_MIME
                {
                    DND_EXTRACT_SERVICE_NAME
                        .lock()
                        .ok()
                        .and_then(|g| g.clone())
                        .unwrap_or_default()
                } else {
                    DND_EXTRACT_OBJECT_PATH.to_string()
                };
                data.set(&data.target(), 8, text.as_bytes());
                return;
            }
            // KDE 모드에서는 uri-list를 제공하지 않았으므로, 혹시
            // 요청이 와도 빈 데이터로 응대해 복사 경로를 막는다.
            if !DRAG_OFFER_URI_LIST.load(std::sync::atomic::Ordering::SeqCst) {
                data.set(&data.target(), 8, b"");
                return;
            }
            let files = DRAG_FILES.lock().map(|g| g.clone()).unwrap_or_default();
            // Percent-encode: set_uris는 비ASCII가 있으면 조용히 아무것도 안 넣는다.
            let uris: Vec<String> = files
                .iter()
                .filter_map(|path| {
                    gtk::glib::filename_to_uri(path, None)
                        .ok()
                        .map(|uri| uri.to_string())
                })
                .collect();
            let uris: Vec<&str> = uris.iter().map(|s| s.as_str()).collect();
            data.set_uris(&uris);
        });
        view.connect_button_press_event(|_, event| {
            if event.button() == 1 {
                if let Ok(mut guard) = ARMED_DRAG.lock() {
                    *guard = None;
                }
            }
            gtk::glib::Propagation::Proceed
        });
        view.connect_button_release_event(|_, event| {
            if event.button() == 1 {
                if let Ok(mut guard) = ARMED_DRAG.lock() {
                    *guard = None;
                }
            }
            gtk::glib::Propagation::Proceed
        });
    });
    if result.is_err() {
        if let Ok(mut guard) = DRAG_HANDLERS_INSTALLED.lock() {
            if let Some(installed) = guard.as_mut() {
                installed.remove(&label);
            }
        }
    }
    result.map_err(|e| e.to_string())
}

/// press_x/press_y: 누른 지점 (JS clientX/Y). drag_id: JS 드래그 번호.
#[tauri::command]
async fn arm_drag_out(
    window: tauri::WebviewWindow,
    paths: Vec<String>,
    archive: String,
    selected: Vec<String>,
    press_x: f64,
    press_y: f64,
    drag_id: u64,
) -> Result<(), String> {
    let tmp = std::env::temp_dir();
    let mut files: Vec<PathBuf> = Vec::new();
    for p in &paths {
        let path = PathBuf::from(p);
        // 우리가 만든 드래그 임시 폴더 안 파일만 허용
        let ours = path
            .strip_prefix(&tmp)
            .ok()
            .and_then(|rel| rel.components().next())
            .map(|c| {
                c.as_os_str()
                    .to_string_lossy()
                    .starts_with("bufflozip-drag-")
            })
            .unwrap_or(false);
        if !ours || !path.exists() {
            return Err(format!("드래그할 파일이 없습니다: {p}"));
        }
        files.push(path);
    }
    // 같은 항목/부모-자식이 겹쳐 들어가면 탐색기가 두 번 복사해
    // 중복 팝업이 또 뜬다. 부모가 있으면 자식은 빼고 한 번씩만 전달한다.
    files.sort();
    files.dedup();
    let mut deduped: Vec<PathBuf> = Vec::new();
    for f in files {
        if deduped.iter().any(|parent: &PathBuf| f.starts_with(parent)) {
            continue;
        }
        deduped.push(f);
    }
    let files = deduped;
    if files.is_empty() {
        return Err("꺼낼 파일이 없습니다".into());
    }
    #[cfg(target_os = "linux")]
    {
        install_drag_handlers(&window)?;
        let app = window.app_handle().clone();
        let mut guard = ARMED_DRAG.lock().map_err(|e| e.to_string())?;
        *guard = Some(ArmedDrag {
            files,
            archive,
            selected,
            armed_at: std::time::Instant::now(),
            app,
            window_label: window.label().to_string(),
            press_x,
            press_y,
            id: drag_id,
        });
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, files, archive, selected, press_x, press_y, drag_id);
        Err("드래그로 꺼내기는 리눅스에서만 됩니다".into())
    }
}

/// 예약한 드래그 취소 (클릭만 하고 놓은 경우 등).
/// drag_id가 지금 예약과 맞을 때만 지운다 — 늦게 도착한 취소가
/// 다음 드래그의 예약을 지우지 않게.
#[tauri::command]
fn disarm_drag_out(drag_id: u64) {
    #[cfg(target_os = "linux")]
    if let Ok(mut guard) = ARMED_DRAG.lock() {
        if guard.as_ref().map(|a| a.id) == Some(drag_id) {
            *guard = None;
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = drag_id;
}

// ---------- CLI 실행 (하단 float 패널로 출력 스트리밍) ----------
// v21: 동시에 여러 명령을 실행할 수 있다. 한 앱을 빌드해 실행 중(cargo run 등)이어도
// 다른 앱을 또 빌드/실행할 수 있다. 작업마다 번호를 붙여 출력에 표시한다.
struct CliJob {
    child: std::process::Child,
    window_label: String,
}
static CLI_JOBS: Mutex<Option<std::collections::HashMap<u64, CliJob>>> = Mutex::new(None);
static CLI_JOB_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn cli_jobs() -> std::sync::MutexGuard<'static, Option<std::collections::HashMap<u64, CliJob>>> {
    let mut guard = CLI_JOBS.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(std::collections::HashMap::new());
    }
    guard
}

fn cli_running_count() -> usize {
    cli_jobs().as_ref().map(|m| m.len()).unwrap_or(0)
}

#[derive(Clone, Serialize)]
struct CliLine {
    stream: String, // stdout | stderr | info
    text: String,
}

#[derive(Clone, Serialize)]
struct CliDone {
    code: Option<i32>,
    running: usize, // 이 작업이 끝난 뒤에도 남아 있는 실행 중 작업 수
}

fn emit_cli(app: &tauri::AppHandle, stream: &str, text: String) {
    // 모든 창에 보낸다: 실행 중인 앱의 창이 뒤에 있어도 새 창에서 출력이 보인다.
    let line = CliLine {
        stream: stream.into(),
        text,
    };
    let _ = app.emit("cli-output", line);
}

fn emit_cli_done(app: &tauri::AppHandle, code: Option<i32>) {
    let _ = app.emit(
        "cli-done",
        CliDone {
            code,
            running: cli_running_count(),
        },
    );
}

// ---------- 내장 스크립트 템플릿 (v17) ----------
// build-appimage.sh / install-appimage.sh / build-fast.sh / deploy.sh 내용을 넣어 둔다.
// 실행 명령이 이 스크립트들을 가리키는데 풀기 경로에 파일이 없으면
// 템플릿으로 만들어 주고, 이미 있으면 절대 덮어쓰지 않는다.
const TEMPLATE_BUILD_APPIMAGE: &str = include_str!("../templates/build-appimage.sh");
const TEMPLATE_INSTALL_APPIMAGE: &str = include_str!("../templates/install-appimage.sh");
const TEMPLATE_BUILD_FAST: &str = include_str!("../templates/build-fast.sh");
const TEMPLATE_BUILD_RELEASE: &str = include_str!("../templates/build-release.sh");
const TEMPLATE_DEPLOY: &str = include_str!("../templates/deploy.sh");

fn script_template(name: &str) -> Option<&'static str> {
    match name {
        "build-appimage.sh" => Some(TEMPLATE_BUILD_APPIMAGE),
        "install-appimage.sh" => Some(TEMPLATE_INSTALL_APPIMAGE),
        "build-fast.sh" => Some(TEMPLATE_BUILD_FAST),
        "build-release.sh" => Some(TEMPLATE_BUILD_RELEASE),
        "deploy.sh" => Some(TEMPLATE_DEPLOY),
        _ => None,
    }
}

/// 명령에서 내장 템플릿 스크립트 이름을 전부 찾는다.
/// "./build-appimage.sh && ./install-appimage.sh"처럼 이어 붙인 명령도
/// 두 스크립트 모두 템플릿으로 만들 수 있게 한다 (v21).
fn command_script_names(command: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for tok in command.split_whitespace() {
        let base = tok.trim_matches(|c| c == '"' || c == '\'').rsplit('/').next().unwrap_or("");
        if script_template(base).is_some() && !names.iter().any(|n| n == base) {
            names.push(base.to_string());
        }
    }
    names
}

fn command_script_name(command: &str) -> Option<String> {
    command_script_names(command).into_iter().next()
}

/// 스크립트가 없을 때 만들 위치: 작업 폴더에 프로젝트가 없으면
/// 안쪽 프로젝트 폴더(src-tauri/tauri.conf.json 또는 Cargo.toml)를 찾는다.
fn script_workdir(command: &str, workdir: &Path) -> PathBuf {
    let Some(name) = command_script_name(command) else {
        return workdir.to_path_buf();
    };
    if workdir.join(&name).is_file()
        || workdir.join("src-tauri/tauri.conf.json").is_file()
        || workdir.join("Cargo.toml").is_file()
    {
        return workdir.to_path_buf();
    }
    let mut queue: Vec<(PathBuf, usize)> = vec![(workdir.to_path_buf(), 0)];
    while let Some((dir, depth)) = queue.first().cloned() {
        queue.remove(0);
        if depth >= 4 { continue; }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut subdirs: Vec<PathBuf> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() { continue; }
            let n = entry.file_name().to_string_lossy().into_owned();
            if matches!(n.as_str(), "target" | "node_modules" | ".git") || n.starts_with('.') { continue; }
            if path.join(&name).is_file()
                || path.join("src-tauri/tauri.conf.json").is_file()
                || path.join("Cargo.toml").is_file()
            {
                return path;
            }
            subdirs.push(path);
        }
        subdirs.sort();
        for d in subdirs { queue.push((d, depth + 1)); }
    }
    workdir.to_path_buf()
}

/// 템플릿 스크립트가 없으면 만들어 주고 만든 경로들을 돌려준다.
/// 이미 있으면 덮어쓰지 않는다. 이어 붙인 명령의 스크립트도 전부 만든다.
fn ensure_script_template(command: &str, workdir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut made = Vec::new();
    for name in command_script_names(command) {
        let path = workdir.join(&name);
        if path.exists() {
            // v24: 옛 build-release.sh 템플릿(v1)은 실행 파일을 못 찾는
            // 문제가 있어, 내장 템플릿으로 만든 파일이면 새것으로 교체한다.
            // v25: v2도 AppImage 환경변수를 물려줘 fcitx Gtk-WARNING이
            // 났으므로 v3으로 교체한다.
            // 사용자가 직접 만든 파일(표시가 없음)은 건드리지 않는다.
            let old_template = name == "build-release.sh"
                && std::fs::read_to_string(&path)
                    .map(|c| c.contains("OMA-Zip 내장 템플릿")
                        && !c.contains("bufflo-template: build-release v3"))
                    .unwrap_or(false);
            if !old_template {
                continue;
            }
        }
        let body = match script_template(&name) { Some(b) => b, None => continue };
        std::fs::write(&path, body).map_err(|e| format!("{name} 템플릿 만들기 실패: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
        }
        made.push(path);
    }
    Ok(made)
}

/// cargo 명령이면 Cargo.toml이 있는 안쪽 폴더를 찾는다 (v16).
/// 풀기 경로(예: ~/tree)에 풀어도 실제 프로젝트는 그 안쪽 폴더
/// (예: ~/tree/bufflozip/src-tauri)에 있는 경우가 많아, 작업 폴더에
/// Cargo.toml이 없으면 하위 폴더를 얕은 곳부터 찾아 그 안에서 실행한다.
/// target·node_modules·.git 안은 보지 않는다.
fn is_cargo_command(command: &str) -> bool {
    // "cargo run"뿐 아니라 "env -u LD_LIBRARY_PATH -u WEBKIT_EXEC_PATH cargo run"처럼
    // env가 앞에 붙은 형태도 cargo 명령으로 본다.
    let toks: Vec<&str> = command.split_whitespace().collect();
    toks.iter().any(|t| *t == "cargo")
        && (toks.first() == Some(&"cargo") || toks.first() == Some(&"env"))
}

fn cargo_workdir(command: &str, workdir: &Path) -> PathBuf {
    if !is_cargo_command(command) || workdir.join("Cargo.toml").is_file() {
        return workdir.to_path_buf();
    }
    // 너비 우선으로 얕은 Cargo.toml을 먼저 찾는다 (최대 깊이 4).
    let mut queue: Vec<(PathBuf, usize)> = vec![(workdir.to_path_buf(), 0)];
    let mut found: Vec<PathBuf> = Vec::new();
    while let Some((dir, depth)) = queue.first().cloned() {
        queue.remove(0);
        if depth >= 4 {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut subdirs: Vec<PathBuf> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if matches!(name.as_str(), "target" | "node_modules" | ".git") || name.starts_with('.') {
                continue;
            }
            if path.join("Cargo.toml").is_file() {
                found.push(path.clone());
            }
            subdirs.push(path);
        }
        subdirs.sort();
        for d in subdirs {
            queue.push((d, depth + 1));
        }
        if !found.is_empty() {
            break;
        }
    }
    // 같은 깊이에 여럿이면 방금 푼 쪽(Cargo.toml 수정 시각 최신)을 먼저.
    found.sort_by_key(|p| {
        std::cmp::Reverse(
            p.join("Cargo.toml")
                .metadata()
                .and_then(|m| m.modified())
                .ok(),
        )
    });
    // src-tauri처럼 실행 파일이 있는 쪽을 우선한다.
    if let Some(p) = found.iter().find(|p| p.file_name().map(|n| n == "src-tauri").unwrap_or(false)) {
        return p.clone();
    }
    found.into_iter().next().unwrap_or_else(|| workdir.to_path_buf())
}

/// AppImage로 실행 중이면 자식 프로세스가 AppImage 마운트(/tmp/.mount_*)를
/// 가리키는 환경변수를 그대로 물려받는다. 그대로 두면 자식 GTK 앱이
/// OMA-Zip 마운트 안에서 입력기 모듈(im-fcitx5.so 등)을 찾다가
/// "Gtk-WARNING: .../immodules/im-fcitx5.so: 열 수 없습니다 /
/// Loading IM context type 'fcitx' failed" 경고를 내고, 자식 앱에서
/// 한국어 입력이 안 될 수 있다. 앱 자체가 죽는 오류는 아니다.
/// 그래서 CLI·xdg-open 자식에게는 마운트를 가리키는 값만 걷어낸다.
/// GTK_IM_MODULE=fcitx 자체는 남겨서 시스템 모듈로 정상 로드되게 한다.
fn points_to_appimage_mount(value: &str, appdir: Option<&str>) -> bool {
    value.contains("/.mount_")
        || appdir.map(|d| !d.is_empty() && value.starts_with(d)).unwrap_or(false)
}

fn filter_mount_entries(value: &str, appdir: Option<&str>) -> Option<String> {
    let kept: Vec<&str> = value
        .split(':')
        .filter(|e| !e.is_empty() && !points_to_appimage_mount(e, appdir))
        .collect();
    if kept.is_empty() { None } else { Some(kept.join(":")) }
}

fn clean_child_env(cmd: &mut std::process::Command) {
    let appdir = std::env::var("APPDIR").ok();
    let appdir = appdir.as_deref();
    // AppImage 런타임이 넣는 변수 자체는 자식에게 넘기지 않는다.
    for key in ["APPDIR", "APPIMAGE", "ARGV0", "OWD"] {
        cmd.env_remove(key);
    }
    // 콜론으로 이어진 경로 목록: 마운트 항목만 빼고 나머지는 유지.
    for key in [
        "LD_LIBRARY_PATH", "LD_PRELOAD", "PATH", "XDG_DATA_DIRS", "XDG_CONFIG_DIRS",
        "GTK_PATH", "GIO_EXTRA_MODULES", "GST_PLUGIN_PATH", "GST_PLUGIN_SYSTEM_PATH",
        "QT_PLUGIN_PATH", "QML2_IMPORT_PATH", "PYTHONPATH",
    ] {
        if let Ok(value) = std::env::var(key) {
            match filter_mount_entries(&value, appdir) {
                Some(clean) if clean != value => { cmd.env(key, clean); }
                None => { cmd.env_remove(key); }
                _ => {}
            }
        }
    }
    // 단일 경로 변수: 마운트를 가리키면 통째로 지워 시스템 기본값을 쓰게 한다.
    for key in [
        "GTK_IM_MODULE_FILE", "GTK_EXE_PREFIX", "GTK_DATA_PREFIX", "GIO_MODULE_DIR",
        "GSETTINGS_SCHEMA_DIR", "WEBKIT_EXEC_PATH", "PYTHONHOME", "PERLLIB",
        "FONTCONFIG_PATH", "FONTCONFIG_FILE",
    ] {
        if let Ok(value) = std::env::var(key) {
            if points_to_appimage_mount(&value, appdir) {
                cmd.env_remove(key);
            }
        }
    }
}

/// 명령을 bash -lc 로 실행하고 stdout/stderr를 줄 단위로 화면에 보낸다.
/// 끝나면 종료 코드를 cli-done 이벤트로 보낸다.
/// v21: 동시에 여러 개 실행 가능 — 한 앱이 실행 중이어도 다른 앱을 또 실행할 수 있다.
#[tauri::command]
fn run_cli(app: tauri::AppHandle, window: tauri::WebviewWindow, command: String, cwd: String) -> Result<u64, String> {
    let command = command.trim().to_string();
    if command.is_empty() {
        return Err("실행할 명령이 비어 있습니다".into());
    }
    let workdir = if cwd.trim().is_empty() {
        home()
    } else {
        expand(&cwd)
    };
    if !workdir.is_dir() {
        return Err(format!("작업 폴더가 없습니다: {}", workdir.display()));
    }
    // cargo run 등은 Cargo.toml이 있는 안쪽 폴더에서 실행한다.
    let workdir = cargo_workdir(&command, &workdir);
    // 내장 템플릿 스크립트(build-appimage.sh·install-appimage.sh 등)가 없으면 만든다.
    let workdir = script_workdir(&command, &workdir);
    let created_templates = ensure_script_template(&command, &workdir)?;
    let job_id = CLI_JOB_COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    let mut cmd = std::process::Command::new("bash");
    clean_child_env(&mut cmd);
    cmd.arg("-lc")
        .arg(&command)
        .current_dir(&workdir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(unix)]
    {
        // 작업마다 별도 프로세스 그룹: 중지할 때 그 작업의 자식 앱까지 같이 멈춘다.
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn().map_err(|e| format!("실행 실패: {e}"))?;
    for path in &created_templates {
        emit_cli(&app, "info", format!("📄 내장 템플릿으로 만들었어요: {}", path.display()));
    }
    emit_cli(
        &app,
        "info",
        format!("[#{job_id}] $ {command}   (폴더: {})", workdir.display()),
    );
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    if let Some(jobs) = cli_jobs().as_mut() {
        jobs.insert(
            job_id,
            CliJob {
                child,
                window_label: window.label().to_string(),
            },
        );
    }
    fn spawn_pipe<R: std::io::Read + Send + 'static>(
        app: tauri::AppHandle,
        pipe: Option<R>,
        name: &'static str,
        job_id: u64,
    ) {
        if let Some(pipe) = pipe {
            std::thread::spawn(move || {
                use std::io::BufRead;
                let reader = std::io::BufReader::new(pipe);
                for line in reader.lines() {
                    match line {
                        Ok(text) => emit_cli(&app, name, format!("[#{job_id}] {text}")),
                        Err(_) => break,
                    }
                }
            });
        }
    }
    spawn_pipe(app.clone(), stdout, "stdout", job_id);
    spawn_pipe(app.clone(), stderr, "stderr", job_id);
    // 종료 감시 스레드 (작업마다 따로)
    std::thread::spawn(move || loop {
        let done = {
            let mut guard = cli_jobs();
            let Some(jobs) = guard.as_mut() else { return };
            match jobs.get_mut(&job_id) {
                Some(job) => match job.child.try_wait() {
                    Ok(Some(status)) => {
                        jobs.remove(&job_id);
                        Some(status.code())
                    }
                    Ok(None) => None,
                    Err(_) => {
                        jobs.remove(&job_id);
                        Some(None)
                    }
                },
                None => return, // 중지됨
            }
        };
        match done {
            Some(code) => {
                std::thread::sleep(std::time::Duration::from_millis(150));
                emit_cli(
                    &app,
                    "info",
                    match code {
                        Some(0) => format!("[#{job_id}] ✔ 완료 (종료 코드 0)"),
                        Some(c) => format!("[#{job_id}] ✖ 실패 (종료 코드 {c})"),
                        None => format!("[#{job_id}] ■ 종료됨"),
                    },
                );
                emit_cli_done(&app, code);
                return;
            }
            None => std::thread::sleep(std::time::Duration::from_millis(200)),
        }
    });
    Ok(job_id)
}

/// 실행 중인 CLI 명령 전부 중지 (프로세스 그룹째)
#[tauri::command]
fn stop_cli(app: tauri::AppHandle) -> Result<(), String> {
    let jobs: Vec<(u64, CliJob)> = {
        let mut guard = cli_jobs();
        match guard.as_mut() {
            Some(map) => map.drain().collect(),
            None => Vec::new(),
        }
    };
    for (job_id, mut job) in jobs {
        #[cfg(unix)]
        {
            // bash만이 아니라 그 아래 실행 중인 앱까지 그룹으로 멈춘다.
            let pid = job.child.id();
            let _ = std::process::Command::new("kill")
                .args(["-TERM", &format!("-{pid}")])
                .status();
        }
        let _ = job.child.kill();
        let _ = job.child.wait();
        emit_cli(&app, "info", format!("[#{job_id}] ■ 중지했어요"));
    }
    emit_cli_done(&app, None);
    Ok(())
}

// ---------- v36: 업데이트 확인 / 오류 로그 / 설정 백업 ----------

pub const APP_VERSION: &str = "0.41.0";

/// 개인정보 경로 마스킹: 홈 경로와 사용자 이름을 가린다.
fn mask_paths(text: &str) -> String {
    let mut out = text.to_string();
    let h = home().to_string_lossy().into_owned();
    if h.len() > 1 {
        out = out.replace(&h, "~");
    }
    // 다른 사용자 홈 경로도 가린다 (/home/<이름>/, /Users/<이름>/).
    for prefix in ["/home/", "/Users/"] {
        let mut masked = String::with_capacity(out.len());
        let mut rest = out.as_str();
        while let Some(pos) = rest.find(prefix) {
            masked.push_str(&rest[..pos]);
            masked.push_str(prefix);
            masked.push_str("<user>");
            let after = &rest[pos + prefix.len()..];
            let end = after.find('/').unwrap_or(after.len());
            rest = &after[end..];
        }
        masked.push_str(rest);
        out = masked;
    }
    out
}

fn log_path() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local").join("state"));
    base.join("bufflozip").join("error.log")
}

fn timestamp_now() -> String {
    // 외부 크레이트 없이 UTC 초 단위 타임스탬프 (로그 정렬용)
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix:{secs}")
}

/// 오류 로그 파일에 한 줄 추가. 경로는 마스킹해서 저장한다.
/// 1MB를 넘으면 .old로 돌려 무한히 커지지 않게 한다.
fn append_error_log(message: &str) {
    let path = log_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 1024 * 1024 {
            let _ = std::fs::rename(&path, path.with_extension("log.old"));
        }
    }
    let line = format!("[{}] [v{}] {}\n", timestamp_now(), APP_VERSION, mask_paths(message.trim()));
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(line.as_bytes());
    }
}

fn install_panic_log_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        append_error_log(&format!("panic: {info}"));
        prev(info);
    }));
}

/// 프론트에서 발생한 오류를 로그 파일에 기록 (자동 전송 없음)
#[tauri::command]
fn log_error(message: String) {
    append_error_log(&message);
}

/// 로그 내보내기: 사용자가 설정에서 동의(버튼 클릭)했을 때만 호출된다.
/// 마스킹된 복사본을 다운로드 폴더에 만들고 경로를 돌려준다. 자동 전송은 없다.
#[tauri::command]
fn export_log() -> Result<String, String> {
    let src = log_path();
    let body = std::fs::read_to_string(&src)
        .unwrap_or_else(|_| "(아직 기록된 오류가 없습니다)\n".to_string());
    let dest_dir = home().join("Downloads");
    std::fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;
    let dest = dest_dir.join("omazip-error-log.txt");
    let header = format!(
        "OMA-Zip v{} 오류 로그 (경로는 마스킹됨)\n내보낸 시각: {}\n---\n",
        APP_VERSION,
        timestamp_now()
    );
    std::fs::write(&dest, format!("{header}{}", mask_paths(&body))).map_err(|e| e.to_string())?;
    Ok(dest.to_string_lossy().into_owned())
}

fn parse_version_parts(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches('v')
        .split(|c: char| c == '.' || c == '-' || c == '+')
        .map(|part| part.chars().take_while(|c| c.is_ascii_digit()).collect::<String>())
        .map(|digits| digits.parse::<u64>().unwrap_or(0))
        .collect()
}

fn version_is_newer(latest: &str, current: &str) -> bool {
    let a = parse_version_parts(latest);
    let b = parse_version_parts(current);
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    pub update_available: bool,
    pub download_url: String,
    pub notes: String,
}

/// 업데이트 확인. URL은 http/https만 허용하고, 응답은
/// {"version":"0.37.0","download_url":"https://...","notes":"..."} JSON
/// 또는 버전 문자열 한 줄을 받는다. 확인만 하고 설치는 하지 않는다.
#[tauri::command]
async fn check_update(url: String) -> Result<UpdateInfo, String> {
    let url = url.trim().to_string();
    if url.is_empty() {
        return Err("업데이트 확인 URL이 비어 있습니다. 설정에서 URL을 입력하세요.".into());
    }
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("업데이트 URL은 http:// 또는 https:// 로 시작해야 합니다.".into());
    }
    let body = tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
        // curl이 있으면 쓰고, 없으면 wget. 인자 배열로 넘겨 주입을 막는다.
        let curl = std::process::Command::new("curl")
            .args(["-fsSL", "--max-time", "10", "--", &url])
            .output();
        match curl {
            Ok(out) if out.status.success() => {
                Ok(String::from_utf8_lossy(&out.stdout).into_owned())
            }
            Ok(out) => Err(format!(
                "업데이트 확인 실패: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )),
            Err(_) => {
                let out = std::process::Command::new("wget")
                    .args(["-qO-", "--timeout=10", "--", &url])
                    .output()
                    .map_err(|e| format!("curl/wget 실행 실패: {e}"))?;
                if out.status.success() {
                    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
                } else {
                    Err("업데이트 확인 실패 (wget)".into())
                }
            }
        }
    })
    .await
    .map_err(|e| e.to_string())??;
    let (latest, download_url, notes) =
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(body.trim()) {
            (
                v.get("version").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                v.get("download_url")
                    .or_else(|| v.get("url"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                v.get("notes").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            )
        } else {
            (body.trim().lines().next().unwrap_or("").trim().to_string(), String::new(), String::new())
        };
    if latest.is_empty() || parse_version_parts(&latest).iter().all(|n| *n == 0) {
        return Err("업데이트 응답에서 버전을 읽지 못했습니다.".into());
    }
    Ok(UpdateInfo {
        current: APP_VERSION.into(),
        update_available: version_is_newer(&latest, APP_VERSION),
        latest,
        download_url,
        notes,
    })
}

/// 다운로드 링크 열기 (http/https만)
#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    let url = url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("http/https 링크만 열 수 있습니다.".into());
    }
    std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsBackup {
    pub app: String,
    pub version: String,
    pub exported_at: String,
    pub settings: Settings,
}

/// 설정·북마크 백업 내보내기 (JSON). 다운로드 폴더에 저장하고 경로를 돌려준다.
#[tauri::command]
fn export_settings_backup() -> Result<String, String> {
    let backup = SettingsBackup {
        app: "OMA-Zip".into(),
        version: APP_VERSION.into(),
        exported_at: timestamp_now(),
        settings: get_settings(),
    };
    let dest_dir = home().join("Downloads");
    std::fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;
    let dest = dest_dir.join("omazip-settings-backup.json");
    let text = serde_json::to_string_pretty(&backup).map_err(|e| e.to_string())?;
    std::fs::write(&dest, text).map_err(|e| e.to_string())?;
    Ok(dest.to_string_lossy().into_owned())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportPreview {
    pub version: String,
    pub exported_at: String,
    pub bookmarks: usize,
    pub extract_slots_filled: usize,
    pub recent_files: usize,
    pub favorites: usize,
    pub theme: String,
    pub language: String,
    pub default_format: String,
}

fn read_backup(path: &str) -> Result<SettingsBackup, String> {
    let text = std::fs::read_to_string(expand(path)).map_err(|e| format!("백업 파일을 읽지 못했습니다: {e}"))?;
    // 백업 래퍼 형식과 settings.json 원본 형식을 둘 다 받는다.
    if let Ok(b) = serde_json::from_str::<SettingsBackup>(&text) {
        if b.app == "OMA-Zip" {
            return Ok(b);
        }
    }
    let settings: Settings = serde_json::from_str(&text)
        .map_err(|e| format!("OMA-Zip 설정 백업 형식이 아닙니다: {e}"))?;
    Ok(SettingsBackup {
        app: "OMA-Zip".into(),
        version: String::new(),
        exported_at: String::new(),
        settings,
    })
}

/// 복원 전 미리보기: 무엇이 들어 있는지 개수만 보여준다 (아직 적용 안 함)
#[tauri::command]
fn preview_settings_import(path: String) -> Result<ImportPreview, String> {
    let b = read_backup(&path)?;
    let s = &b.settings;
    Ok(ImportPreview {
        version: b.version,
        exported_at: b.exported_at,
        bookmarks: s.bookmarks.len(),
        extract_slots_filled: s.extract_slots.iter().filter(|x| !x.path.trim().is_empty()).count(),
        recent_files: s.recent_files.len(),
        favorites: s.favorites.len(),
        theme: s.theme.clone(),
        language: s.language.clone(),
        default_format: s.default_format.clone(),
    })
}

/// 설정·북마크 복원. 현재 설정은 settings.json.bak으로 백업한 뒤 교체한다.
#[tauri::command]
fn import_settings(path: String) -> Result<Settings, String> {
    let b = read_backup(&path)?;
    let cur = settings_path();
    if cur.exists() {
        let _ = std::fs::copy(&cur, cur.with_extension("json.bak"));
    }
    save_settings(b.settings)?;
    Ok(get_settings())
}

pub fn run() {
    install_panic_log_hook();
    // 파일 연결로 다시 실행되면 떠 있는 인스턴스에 새 창을 띄우게 하고 이 프로세스는 종료한다.
    if get_settings().dolphin_menu {
        let _ = register_dolphin_servicemenus();
    }
    let request = arg_launch_request();
    if !acquire_single_instance(&request) {
        return;
    }
    // 첫 창이 가져갈 시작 요청. 압축 파일이 여러 개면 첫 개는 첫 창,
    // 나머지는 setup 뒤 새 창으로 연다.
    let mut extra_archives: Vec<String> = Vec::new();
    if !request.files.is_empty() {
        let mut initial = request.clone();
        if initial.mode != "compress" && initial.files.len() > 1 {
            extra_archives = initial.files.split_off(1);
        }
        if let Ok(mut guard) = INITIAL_REQUEST.lock() {
            *guard = Some(initial);
        }
    }
    tauri::Builder::default()
        .setup(|app| {
            if let Ok(mut guard) = APP_HANDLE.lock() {
                *guard = Some(app.handle().clone());
            }
            // 파일 연결로 처음 실행될 때도 창이 뒤에 뜨지 않게 앞으로.
            show_main_window(app.handle());
            for f in extra_archives {
                open_new_window(
                    app.handle(),
                    Some(LaunchRequest { mode: "extract".into(), format: String::new(), files: vec![f] }),
                    false,
                );
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            home_dir,
            take_initial_request,
            take_launch_request,
            open_archive,
            extract_to,
            create_archive,
            cancel_job,
            add_files,
            delete_entries,
            test_archive,
            list_dir,
            make_dir,
            open_external,
            open_entry,
            prepare_drag_out,
            arm_drag_out,
            disarm_drag_out,
            run_cli,
            stop_cli,
            extract_conflicts,
            checksum_manifest,
            preview_entry,
            rename_entry,
            zip_comment,
            set_zip_comment,
            convert_format,
            repair_zip,
            split_join,
            split_file,
            missing_parts,
            search_contents,
            find_duplicates,
            bomb_report,
            keyring_store,
            keyring_load,
            notify_done,
            check_update,
            open_url,
            log_error,
            export_log,
            export_settings_backup,
            preview_settings_import,
            import_settings,
            dolphin_menu_status,
            install_dolphin_menu,
            remove_dolphin_menu
        ])
        .run(tauri::generate_context!())
        .expect("OMA-Zip 실행 오류");
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::is_kde_session_env;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |key| map.get(key).cloned()
    }

    #[test]
    fn kde_desktop_detected() {
        assert!(is_kde_session_env(env(&[("XDG_CURRENT_DESKTOP", "KDE")])));
        assert!(is_kde_session_env(env(&[(
            "XDG_CURRENT_DESKTOP",
            "KDE:Plasma"
        )])));
        assert!(is_kde_session_env(env(&[("KDE_FULL_SESSION", "true")])));
        assert!(is_kde_session_env(env(&[(
            "XDG_SESSION_DESKTOP",
            "plasma"
        )])));
        assert!(is_kde_session_env(env(&[("DESKTOP_SESSION", "plasma")])));
    }

    #[test]
    fn launch_args_compress_and_extract() {
        let (mode, format, paths) = super::parse_launch_args(&[
            "--compress".into(), "/tmp/a b.txt".into(), "/tmp/폴더".into(),
        ]);
        assert_eq!(mode, "compress");
        assert_eq!(format, "");
        assert_eq!(paths, vec!["/tmp/a b.txt".to_string(), "/tmp/폴더".to_string()]);
        let (mode, format, paths) = super::parse_launch_args(&[
            "--compress".into(), "tar.zst".into(), "/tmp/폴더".into(),
        ]);
        assert_eq!((mode.as_str(), format.as_str()), ("compress", "tar.zst"));
        assert_eq!(paths, vec!["/tmp/폴더".to_string()]);
        let (mode, format, paths) = super::parse_launch_args(&[
            "--compress".into(), "zip".into(), "/tmp/폴더".into(),
        ]);
        assert_eq!((mode.as_str(), format.as_str()), ("compress", "zip"));
        assert_eq!(paths.len(), 1);
        let (mode, format, paths) = super::parse_launch_args(&[
            "--compress-dialog".into(), "/tmp/폴더".into(),
        ]);
        assert_eq!((mode.as_str(), format.as_str()), ("compress", ""));
        assert_eq!(paths.len(), 1);
        let (mode, _, paths) = super::parse_launch_args(&["--extract".into(), "/tmp/x.tar.zst".into()]);
        assert_eq!(mode, "extract");
        assert_eq!(paths.len(), 1);
        // 모드 없이 압축 파일만 오면 기존 파일 연결 동작(extract)은
        // arg_launch_request가 정하고, 해석 단계에서는 모드가 비어 있다.
        let (mode, _, _) = super::parse_launch_args(&["/tmp/x.zip".into()]);
        assert_eq!(mode, "");
        let (mode, _, paths) = super::parse_launch_args(&["--".into(), "-이름.txt".into()]);
        assert_eq!(mode, "");
        assert_eq!(paths, vec!["-이름.txt".to_string()]);
    }

    #[test]
    fn servicemenu_contents_have_actions() {
        let menus = super::servicemenu_contents("/home/z/.local/opt/bufflozip/OMA-Zip.AppImage");
        assert_eq!(menus.len(), 2);
        assert!(menus[0].1.contains("MimeType=all/allfiles;inode/directory;"));
        assert!(menus[0].1.contains("Name=폴더이름.tar.zst로 압축하기"));
        assert!(menus[0].1.contains("--compress tar.zst %F"));
        assert!(menus[0].1.contains("Name=폴더이름.zip으로 압축하기"));
        assert!(menus[0].1.contains("--compress zip %F"));
        assert!(menus[0].1.contains("Name=다음으로 압축하기..."));
        assert!(menus[0].1.contains("--compress-dialog %F"));
        assert!(menus[1].1.contains("application/x-zstd-compressed-tar;"));
        assert!(menus[1].1.contains("Name=OMA-Zip으로 풀기/열기"));
        assert!(menus[1].1.contains("--extract %F"));
        assert_eq!(super::desktop_exec_escape("/tmp/a b%c"), "/tmp/a b%%c");
    }

    #[test]
    fn script_template_created_only_when_missing() {
        let dir = std::env::temp_dir().join(format!("bufflozip-tpl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let made = super::ensure_script_template("./build-appimage.sh --install-deps --install", &dir).unwrap();
        assert_eq!(made.len(), 1);
        let body = std::fs::read_to_string(dir.join("build-appimage.sh")).unwrap();
        assert!(body.contains("--install-deps"));
        // 이미 있으면 덮어쓰지 않는다
        std::fs::write(dir.join("build-appimage.sh"), "mine").unwrap();
        let again = super::ensure_script_template("./build-appimage.sh", &dir).unwrap();
        assert!(again.is_empty());
        // v21: build 후 install 이어 붙인 명령은 두 스크립트 모두 만든다
        let both = super::ensure_script_template("./build-appimage.sh && ./install-appimage.sh", &dir).unwrap();
        assert_eq!(both.len(), 1); // build는 이미 있어 install만 새로 만듦
        assert!(dir.join("install-appimage.sh").is_file());
        assert_eq!(
            super::command_script_names("./build-appimage.sh && ./install-appimage.sh"),
            vec!["build-appimage.sh".to_string(), "install-appimage.sh".to_string()]
        );
        assert_eq!(std::fs::read_to_string(dir.join("build-appimage.sh")).unwrap(), "mine");
        assert_eq!(super::command_script_name("./deploy.sh").as_deref(), Some("deploy.sh"));
        assert_eq!(super::command_script_name("cargo run"), None);
        assert!(super::is_cargo_command("cargo run"));
        assert!(super::is_cargo_command("env -u LD_LIBRARY_PATH -u WEBKIT_EXEC_PATH cargo run"));
        assert!(super::is_cargo_command("cargo build --release"));
        // v23: cargo build --release && ./build-release.sh --run-only 프리셋은
        // build-release.sh 템플릿을 만들어 준다 (없을 때만, 덮어쓰지 않음).
        assert_eq!(
            super::command_script_names("cargo build --release && ./build-release.sh --run-only"),
            vec!["build-release.sh".to_string()]
        );
        let made = super::ensure_script_template(
            "cargo build --release && ./build-release.sh --run-only", &dir).unwrap();
        assert!(dir.join("build-release.sh").is_file());
        assert!(made.iter().any(|p| p.ends_with("build-release.sh")));
        assert!(!super::is_cargo_command("./deploy.sh"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn non_kde_desktop_not_detected() {
        assert!(!is_kde_session_env(env(&[(
            "XDG_CURRENT_DESKTOP",
            "GNOME"
        )])));
        assert!(!is_kde_session_env(env(&[("XDG_CURRENT_DESKTOP", "XFCE")])));
        assert!(!is_kde_session_env(env(&[])));
    }

    #[test]
    fn appimage_mount_env_is_cleaned_for_children() {
        // fcitx Gtk-WARNING 재현 조건: GTK_IM_MODULE_FILE이 마운트를 가리킴
        assert!(super::points_to_appimage_mount(
            "/tmp/.mount_BuffloILlhaF/usr/lib/gtk-3.0/3.0.0/immodules.cache",
            Some("/tmp/.mount_BuffloILlhaF"),
        ));
        assert!(!super::points_to_appimage_mount(
            "/usr/lib/gtk-3.0/3.0.0/immodules.cache",
            Some("/tmp/.mount_BuffloILlhaF"),
        ));
        // 경로 목록에서는 마운트 항목만 빠지고 시스템 경로는 남는다
        assert_eq!(
            super::filter_mount_entries(
                "/tmp/.mount_BuffloILlhaF/usr/share:/usr/share:/usr/local/share",
                Some("/tmp/.mount_BuffloILlhaF"),
            ).as_deref(),
            Some("/usr/share:/usr/local/share"),
        );
        assert_eq!(
            super::filter_mount_entries("/tmp/.mount_X/usr/lib", None),
            None,
        );
    }

    #[test]
    fn v36_version_compare_and_mask() {
        assert!(super::version_is_newer("0.37.0", "0.36.0"));
        assert!(super::version_is_newer("v1.0.0", "0.36.0"));
        assert!(!super::version_is_newer("0.36.0", "0.36.0"));
        assert!(!super::version_is_newer("0.35.9", "0.36.0"));
        let masked = super::mask_paths("/home/someone/secret/file.zip");
        assert!(!masked.contains("someone") || masked.contains("<user>") || masked.starts_with('~'));
    }
}
