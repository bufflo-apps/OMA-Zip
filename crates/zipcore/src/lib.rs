//! OMA-Zip 핵심 로직: 압축 목록/풀기/만들기/추가/삭제/테스트.
//! 지원: zip(jar), tar, tar.gz(tgz), tar.bz2(tbz2), tar.xz(txz), tar.zst(tzst),
//!       gz/bz2/xz/zst 단일 파일. 7z/rar는 시스템 7z 또는 bsdtar가 있으면 목록/풀기만.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 임시 파일/폴더 이름용 고유 접미사. pid+시각만으로는 병렬 스레드가
/// 같은 시각 틱에 같은 이름을 만들어 서로의 임시 파일을 덮고
/// rename이 No such file로 실패할 수 있어 원자 카운터를 더한다.
fn uniq() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{t}-{n}", std::process::id())
}

/// 압축/풀기 진행 상황 (팝업 표시용). 바이트 기준이라 큰 파일에서도
/// 진행율·속도·예상 남은 시간을 계산할 수 있다.
#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub done_files: usize,
    pub total_files: usize,
    pub current: String,
}

/// 진행 보고 + 취소 신호. 콜백은 최대 100ms에 한 번만 부른다.
pub struct JobControl {
    cancelled: AtomicBool,
    done_bytes: AtomicU64,
    total_bytes: AtomicU64,
    done_files: AtomicUsize,
    total_files: AtomicUsize,
    current: Mutex<String>,
    last_emit: Mutex<Instant>,
    callback: Option<Box<dyn Fn(Progress) + Send + Sync>>,
}
impl JobControl {
    pub fn new(callback: impl Fn(Progress) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self { cancelled: AtomicBool::new(false), done_bytes: AtomicU64::new(0),
            total_bytes: AtomicU64::new(0), done_files: AtomicUsize::new(0),
            total_files: AtomicUsize::new(0), current: Mutex::new(String::new()),
            last_emit: Mutex::new(Instant::now() - Duration::from_secs(1)),
            callback: Some(Box::new(callback)) })
    }
    pub fn cancel(&self) { self.cancelled.store(true, Ordering::SeqCst); }
    pub fn is_cancelled(&self) -> bool { self.cancelled.load(Ordering::SeqCst) }
    fn check(&self) -> io::Result<()> {
        if self.is_cancelled() { Err(io::Error::new(io::ErrorKind::Interrupted, "취소했어요")) } else { Ok(()) }
    }
    fn set_total(&self, bytes: u64, files: usize) {
        self.total_bytes.store(bytes, Ordering::SeqCst);
        self.total_files.store(files, Ordering::SeqCst);
        self.emit(true);
    }
    fn set_current(&self, name: &str) {
        if let Ok(mut c) = self.current.lock() { *c = name.to_string(); }
        self.emit(false);
    }
    fn add_bytes(&self, n: u64) { self.done_bytes.fetch_add(n, Ordering::SeqCst); self.emit(false); }
    fn file_done(&self) { self.done_files.fetch_add(1, Ordering::SeqCst); self.emit(false); }
    fn emit(&self, force: bool) {
        let Some(cb) = &self.callback else { return };
        // 완료 시점 보고는 100ms 간격 제한에 걸려 사라지면 안 된다
        // (빠른 작업은 마지막 보고가 done=0으로 남았다).
        let total = self.total_bytes.load(Ordering::SeqCst);
        let done = self.done_bytes.load(Ordering::SeqCst);
        let force = force || (total > 0 && done >= total);
        if let Ok(mut last) = self.last_emit.lock() {
            if !force && last.elapsed() < Duration::from_millis(100) { return; }
            *last = Instant::now();
        }
        cb(Progress { done_bytes: self.done_bytes.load(Ordering::SeqCst),
            total_bytes: self.total_bytes.load(Ordering::SeqCst),
            done_files: self.done_files.load(Ordering::SeqCst),
            total_files: self.total_files.load(Ordering::SeqCst),
            current: self.current.lock().map(|c| c.clone()).unwrap_or_default() });
    }
}
pub type Job = Option<Arc<JobControl>>;
struct CountingReader<'a> { inner: &'a mut File, job: Job }
impl Read for CountingReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        job_check(&self.job)?;
        let n = self.inner.read(buf)?;
        if let Some(j) = &self.job { j.add_bytes(n as u64); }
        Ok(n)
    }
}
fn job_check(job: &Job) -> io::Result<()> { match job { Some(j) => j.check(), None => Ok(()) } }


pub type ZResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub name: String, // 압축 안 경로 (폴더는 끝에 /)
    pub size: u64,
    pub compressed: u64,
    pub modified: i64, // unix seconds, 0 = 모름
    pub is_dir: bool,
    pub method: String,
    #[serde(default)]
    pub encrypted: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchiveInfo {
    pub path: String,
    pub format: String,
    pub entries: Vec<Entry>,
    pub total_size: u64,
    pub total_compressed: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExtractResult {
    pub files: usize,
    pub bytes: u64,
    pub dest: String,
    /// 작업에 쓴 스레드 수 (멀티코어 병렬 처리)
    pub threads: usize,
    /// 중복 폴더 방지로 벗겨낸 최상위 경로 (예: "bufflozip/"). 없으면 빈 문자열.
    #[serde(default)]
    pub stripped: String,
}

/// 새 압축 옵션. split_bytes=0이면 분할 없음, 그 외에는 조각 최대 크기.
/// level은 tar.zst 압축 수준(1/3/9), skip_compressed는 이미 압축된
/// 파일(zip/mp4/jpg 등)을 tar.zst 안에서 저장만 하고 다시 압축하지 않는다.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateOptions {
    #[serde(default)]
    pub split_bytes: u64,
    #[serde(default = "default_zstd_level")]
    pub level: i32,
    #[serde(default)]
    pub skip_compressed: bool,
    /// AES-256 암호 zip / 암호 7z (빈 문자열 = 암호 없음)
    #[serde(default)]
    pub password: String,
    /// zstd 스레드 수 (0 = 코어 수, 최대 16)
    #[serde(default)]
    pub threads: usize,
    /// 제외 패턴 (glob * ? , 이름/경로 부분 일치)
    #[serde(default)]
    pub exclude_patterns: Vec<String>,
    /// 압축 프로필 이름 (빠름/균형/작게/보관)
    #[serde(default)]
    pub profile: String,
    /// 폴더마다 별도 압축
    #[serde(default)]
    pub each_folder: bool,
}
fn default_zstd_level() -> i32 { 3 }
impl Default for CreateOptions {
    fn default() -> Self { Self { split_bytes: 0, level: 3, skip_compressed: false, password: String::new(), threads: 0, exclude_patterns: Vec::new(), profile: String::new(), each_folder: false } }
}

/// 병렬 작업에 쓸 코어 수. 최소 1, 최대 16.
pub fn thread_count() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 16)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Zip,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    TarZst,
    Gz,
    Bz2,
    Xz,
    Zst,
    External, // 7z, rar 등 (시스템 도구)
    SevenZip,
    Rar,
    Iso,
    Cab,
    Arj,
    Lzh,
}

impl Format {
    pub fn label(&self) -> &'static str {
        match self {
            Format::Zip => "ZIP",
            Format::Tar => "TAR",
            Format::TarGz => "TAR.GZ",
            Format::TarBz2 => "TAR.BZ2",
            Format::TarXz => "TAR.XZ",
            Format::TarZst => "TAR.ZST",
            Format::Gz => "GZ",
            Format::Bz2 => "BZ2",
            Format::Xz => "XZ",
            Format::Zst => "ZST",
            Format::External => "7Z/RAR",
            Format::SevenZip => "7Z",
            Format::Rar => "RAR",
            Format::Iso => "ISO",
            Format::Cab => "CAB",
            Format::Arj => "ARJ",
            Format::Lzh => "LZH",
        }
    }
    pub fn is_tar_family(&self) -> bool {
        matches!(
            self,
            Format::Tar | Format::TarGz | Format::TarBz2 | Format::TarXz | Format::TarZst
        )
    }
    pub fn is_external(&self) -> bool {
        matches!(self, Format::External | Format::SevenZip | Format::Rar | Format::Iso | Format::Cab | Format::Arj | Format::Lzh)
    }
    pub fn is_single(&self) -> bool {
        matches!(self, Format::Gz | Format::Bz2 | Format::Xz | Format::Zst)
    }
}

pub fn detect(path: &Path) -> ZResult<Format> {
    if let Some((base, _)) = split_part(path) {
        return detect(&base);
    }
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let f = if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        Format::TarGz
    } else if name.ends_with(".tar.bz2") || name.ends_with(".tbz2") || name.ends_with(".tbz") {
        Format::TarBz2
    } else if name.ends_with(".tar.xz") || name.ends_with(".txz") {
        Format::TarXz
    } else if name.ends_with(".tar.zst") || name.ends_with(".tzst") {
        Format::TarZst
    } else if name.ends_with(".tar") {
        Format::Tar
    } else if name.ends_with(".zip") || name.ends_with(".jar") || name.ends_with(".war") {
        Format::Zip
    } else if name.ends_with(".gz") {
        Format::Gz
    } else if name.ends_with(".bz2") {
        Format::Bz2
    } else if name.ends_with(".xz") {
        Format::Xz
    } else if name.ends_with(".zst") {
        Format::Zst
    } else if name.ends_with(".7z") {
        Format::SevenZip
    } else if name.ends_with(".rar") {
        Format::Rar
    } else if name.ends_with(".iso") {
        Format::Iso
    } else if name.ends_with(".cab") {
        Format::Cab
    } else if name.ends_with(".arj") {
        Format::Arj
    } else if name.ends_with(".lzh") || name.ends_with(".lha") {
        Format::Lzh
    } else {
        return Err(format!("지원하지 않는 압축 형식입니다: {name}"));
    };
    Ok(f)
}

/// 분할 조각 이름 규칙: 이름.tar.zst.001, .002, ...
/// 조각 경로면 (기준 경로, 조각 번호)를 돌려준다.
pub fn split_part(path: &Path) -> Option<(PathBuf, usize)> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let (base_name, num) = name.rsplit_once('.')?;
    if num.len() != 3 || !num.chars().all(|c| c.is_ascii_digit()) { return None; }
    let index: usize = num.parse().ok()?;
    if index == 0 { return None; }
    let base = path.with_file_name(base_name);
    // 기준 이름이 실제 압축 형식일 때만 분할 조각으로 본다.
    let bn = base_name.to_lowercase();
    let known = [".tar.zst", ".tzst", ".tar.gz", ".tgz", ".tar.bz2", ".tbz2", ".tar.xz", ".txz", ".tar", ".zip", ".7z", ".gz", ".bz2", ".xz", ".zst"]
        .iter().any(|e| bn.ends_with(e));
    if known { Some((base, index)) } else { None }
}
pub fn split_part_path(base: &Path, index: usize) -> PathBuf {
    PathBuf::from(format!("{}.{:03}", base.display(), index))
}
/// 분할 조각이면 첫 조각(.001) 경로로, 아니면 그대로.
pub fn first_part_path(path: &Path) -> PathBuf {
    match split_part(path) {
        Some((base, _)) => split_part_path(&base, 1),
        None => path.to_path_buf(),
    }
}
/// 분할 조각들을 순서대로 이어 읽는 리더. .002를 열어도 .001부터 읽는다.
fn open_reader(path: &Path) -> ZResult<Box<dyn Read>> {
    if let Some((base, _)) = split_part(path) {
        let missing = missing_parts(path);
        if !missing.is_empty() {
            return Err(format!("누락된 분할 조각: {}", missing.join(", ")));
        }
        let first = split_part_path(&base, 1);
        if !first.exists() {
            return Err(format!("분할 파일 첫 조각이 없습니다: {}", first.display()));
        }
        let mut reader: Box<dyn Read> = Box::new(File::open(&first).map_err(err)?);
        let mut index = 2usize;
        loop {
            let part = split_part_path(&base, index);
            if !part.exists() { break; }
            let f = File::open(&part).map_err(err)?;
            reader = Box::new(reader.chain(f));
            index += 1;
        }
        Ok(reader)
    } else {
        Ok(Box::new(File::open(path).map_err(err)?))
    }
}

/// 새 압축 만들 때 쓰는 형식 (확장자로 결정)
pub fn create_format(path: &Path) -> ZResult<Format> {
    let f = detect(path)?;
    match f {
        Format::Zip
        | Format::Tar
        | Format::TarGz
        | Format::TarBz2
        | Format::TarXz
        | Format::TarZst | Format::SevenZip => Ok(f),
        _ => Err("새 압축은 zip, tar, tar.gz, tar.bz2, tar.xz, tar.zst, 7z 만 만들 수 있습니다".into()),
    }
}

// ---------- 공통 유틸 ----------

/// 압축 안 경로를 안전한 상대 경로로. .. 나 절대경로는 제거한다.
pub fn safe_rel(name: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for comp in Path::new(name.replace('\\', "/").as_str()).components() {
        match comp {
            Component::Normal(c) => out.push(c),
            Component::CurDir => {}
            // RootDir, Prefix, ParentDir 는 버린다 (경로 탈출 방지)
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

#[allow(deprecated)]
fn set_mtime(path: &Path, secs: i64) {
    if secs > 0 {
        let t = filetime::FileTime::from_unix_time(secs, 0);
        let _ = filetime::set_file_times(path, t, t);
    }
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    if mode != 0 {
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode & 0o777));
    }
}
#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) {}

/// 선택 항목 필터: None이면 전체, Some이면 그 항목과 그 아래 전부.
fn wanted(filter: &Option<HashSet<String>>, name: &str) -> bool {
    match filter {
        None => true,
        Some(set) => {
            if set.contains(name) {
                return true;
            }
            // 폴더를 선택하면 그 아래 전부
            set.iter().any(|s| {
                let prefix = if s.ends_with('/') {
                    s.clone()
                } else {
                    format!("{s}/")
                };
                name.starts_with(&prefix)
            })
        }
    }
}

/// 큰 파일도 메모리에 올리지 않고 256KiB 조각으로 흘려보낸다.
fn copy_stream_job(reader: &mut dyn Read, writer: &mut dyn Write, job: &Job, current: &str) -> io::Result<u64> {
    if !current.is_empty() { if let Some(j) = job { j.set_current(current); } }
    let mut buf = vec![0u8; 256 * 1024];
    let mut total = 0u64;
    loop {
        job_check(job)?;
        let n = reader.read(&mut buf)?;
        if n == 0 { break; }
        writer.write_all(&buf[..n])?;
        total += n as u64;
        if let Some(j) = job { j.add_bytes(n as u64); }
    }
    Ok(total)
}

fn write_overwrite(dest: &Path, reader: &mut dyn Read) -> io::Result<u64> {
    write_overwrite_job(dest, reader, &None, "")
}
fn write_overwrite_job(dest: &Path, reader: &mut dyn Read, job: &Job, current: &str) -> io::Result<u64> {
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    // 기존 폴더를 파일로 덮으며 통째로 지우지 않는다 (데이터 손실 방지).
    if let Ok(md) = std::fs::symlink_metadata(dest) {
        if md.is_dir() {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists,
                format!("같은 이름의 폴더가 있어 파일로 덮을 수 없어요: {}", dest.display())));
        }
    }
    // 임시 파일에 먼저 쓰고 성공했을 때만 교체한다. 중간에 실패해도
    // 기존 파일이 반쯤 덮인 채 남지 않고, 심볼릭 링크를 따라가지 않는다.
    let parent = dest.parent().filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."));
    // create_new로 잡아야 병렬 스레드·다른 프로세스와 임시 파일이
    // 겹치지 않는다. 겹치면 새 이름으로 다시 시도한다.
    let (tmp, mut out) = {
        let mut attempt = 0;
        loop {
            let cand = parent.join(format!(".omazip-write-{}", uniq()));
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&cand) {
                Ok(f) => break (cand, f),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && attempt < 100 => {
                    attempt += 1;
                }
                Err(e) => return Err(e),
            }
        }
    };
    let result = (|| -> io::Result<u64> {
        let n = copy_stream_job(reader, &mut out, job, current)?;
        out.flush()?;
        drop(out);
        std::fs::rename(&tmp, dest)?;
        Ok(n)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    let n = result?;
    if let Some(j) = job { j.file_done(); }
    Ok(n)
}

/// dest_root 아래 out_path의 중간 폴더가 심볼릭 링크면 링크만 지우고
/// 실제 폴더로 바꿔, 풀기가 dest 밖으로 새지 않게 한다.
fn ensure_safe_parent(dest_root: &Path, out_path: &Path) -> io::Result<()> {
    let Ok(rel) = out_path.strip_prefix(dest_root) else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput,
            format!("풀기 경로가 대상 폴더 밖입니다: {}", out_path.display())));
    };
    let mut cur = dest_root.to_path_buf();
    let comps: Vec<_> = rel.components().collect();
    for comp in comps.iter().take(comps.len().saturating_sub(1)) {
        cur.push(comp.as_os_str());
        if let Ok(md) = std::fs::symlink_metadata(&cur) {
            if md.file_type().is_symlink() {
                std::fs::remove_file(&cur)?;
                std::fs::create_dir_all(&cur)?;
            } else if !md.is_dir() {
                return Err(io::Error::new(io::ErrorKind::AlreadyExists,
                    format!("같은 이름의 파일이 있어 폴더를 만들 수 없어요: {}", cur.display())));
            }
        } else {
            std::fs::create_dir_all(&cur)?;
        }
    }
    Ok(())
}

/// 디스크 경로가 심볼릭 링크면 그 대상을 돌려준다.
fn symlink_target_of(disk: &Path) -> Option<PathBuf> {
    let md = std::fs::symlink_metadata(disk).ok()?;
    if md.file_type().is_symlink() {
        std::fs::read_link(disk).ok()
    } else {
        None
    }
}

/// 풀 때 심볼릭 링크를 다시 만들어도 되는지: 상대 대상이 대상 폴더
/// 안으로만 풀릴 때만 허용한다. 절대 경로/밖으로 나가는 링크는
/// 압축 안에는 그대로 저장되지만(다른 도구로는 복원됨) 우리 풀기는
/// 만들지 않는다 (Zip Slip 방지 자세 유지).
fn symlink_target_safe(dest_root: &Path, out_path: &Path, target: &Path) -> bool {
    if target.as_os_str().is_empty() || target.is_absolute() {
        return false;
    }
    let Ok(rel) = out_path.strip_prefix(dest_root) else { return false };
    // 링크가 놓일 폴더의 깊이에서 시작해 대상 성분을 따라간다.
    let mut depth = rel.components().count().saturating_sub(1) as i64;
    for comp in target.components() {
        match comp {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 { return false; }
            }
            _ => return false,
        }
    }
    true
}

/// out_path에 심볼릭 링크를 만든다. 기존 파일/링크는 교체하고,
/// 비어 있지 않은 폴더는 지우지 않고 오류를 낸다.
fn create_symlink_at(out_path: &Path, target: &Path) -> io::Result<()> {
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    if let Ok(md) = std::fs::symlink_metadata(out_path) {
        if md.is_dir() && !md.file_type().is_symlink() {
            std::fs::remove_dir(out_path)?;
        } else {
            std::fs::remove_file(out_path)?;
        }
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, out_path)
    }
    #[cfg(not(unix))]
    {
        let _ = target;
        Err(io::Error::new(io::ErrorKind::Unsupported, "이 플랫폼에서는 심볼릭 링크를 만들 수 없어요"))
    }
}

// ---------- 목록 ----------

pub fn list(path: &Path) -> ZResult<ArchiveInfo> {
    let normalized = first_part_path(path);
    let path = normalized.as_path();
    if let Some(cached) = list_cache_get(path) { return Ok(cached); }
    let format = detect(path)?;
    if format == Format::Zip && split_part(path).is_some() {
        return Err("분할 zip은 열 수 없습니다. tar.zst 분할 조각(.001)을 여세요".into());
    }
    let entries = match format {
        Format::Zip => list_zip(path)?,
        f if f.is_tar_family() => list_tar(path, f)?,
        f if f.is_single() => vec![single_entry(path, f)?],
        f if f.is_external() => list_external(path, "")?,
        _ => unreachable!(),
    };
    let total_size = entries.iter().map(|e| e.size).sum();
    let total_compressed = entries.iter().map(|e| e.compressed).sum();
    let info = ArchiveInfo {
        path: path.to_string_lossy().into_owned(),
        format: format.label().into(),
        entries,
        total_size,
        total_compressed,
    };
    list_cache_put(path, &info);
    Ok(info)
}

/// 암호가 필요한 형식(헤더 암호화 7z 등)까지 목록을 읽는다.
pub fn list_with_password(path: &Path, password: &str) -> ZResult<ArchiveInfo> {
    if password.is_empty() {
        return list(path);
    }
    let normalized = first_part_path(path);
    let path = normalized.as_path();
    let format = detect(path)?;
    if !format.is_external() {
        return list(path);
    }
    let entries = list_external(path, password)?;
    Ok(ArchiveInfo {
        path: path.to_string_lossy().into_owned(),
        format: format.label().into(),
        total_size: entries.iter().map(|e| e.size).sum(),
        total_compressed: entries.iter().map(|e| e.compressed).sum(),
        entries,
    })
}

/// 압축 파일 전체 크기. 분할 조각이면 모든 조각 합계 (폭탄 비율 계산용).
pub fn archive_bytes(path: &Path) -> u64 {
    if let Some((base, _)) = split_part(path) {
        let mut total = 0u64;
        for i in 1..=999 {
            if let Ok(m) = std::fs::metadata(split_part_path(&base, i)) {
                total += m.len();
            }
        }
        if total > 0 { return total; }
    }
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn zip_modified<R: Read>(f: &zip::read::ZipFile<R>) -> i64 {
    match f.last_modified() {
        Some(dt) => {
            // zip DateTime -> unix seconds (UTC로 간주)
            let days = days_from_civil(dt.year() as i64, dt.month() as u32, dt.day() as u32);
            days * 86400 + dt.hour() as i64 * 3600 + dt.minute() as i64 * 60 + dt.second() as i64
        }
        None => 0,
    }
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = ((m + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn list_zip(path: &Path) -> ZResult<Vec<Entry>> {
    let file = File::open(path).map_err(err)?;
    let mut ar = zip::ZipArchive::new(file).map_err(err)?;
    let mut out = Vec::with_capacity(ar.len());
    for i in 0..ar.len() {
        let f = ar.by_index_raw(i).map_err(err)?;
        out.push(Entry {
            name: f.name().to_string(),
            size: f.size(),
            compressed: f.compressed_size(),
            modified: zip_modified(&f),
            is_dir: f.is_dir(),
            method: format!("{:?}", f.compression()),
            encrypted: f.encrypted(),
        });
    }
    Ok(out)
}

fn tar_reader(path: &Path, format: Format) -> ZResult<Box<dyn Read>> {
    // 큰 버퍼: tar 목록은 파일 데이터를 건너뛰며 전체 스트림을 풀어야 하는데,
    // 기본 작은 버퍼로는 읽기 호출이 수만 번으로 쪼개져 Ark(libarchive)보다
    // 느려진다. 입력·출력 양쪽에 1MiB 버퍼를 둔다.
    let file = BufReader::with_capacity(1 << 20, open_reader(path)?);
    let r: Box<dyn Read> = match format {
        Format::Tar => Box::new(file),
        Format::TarGz => Box::new(BufReader::with_capacity(1 << 20, flate2::read::MultiGzDecoder::new(file))),
        Format::TarBz2 => Box::new(BufReader::with_capacity(1 << 20, bzip2::read::MultiBzDecoder::new(file))),
        Format::TarXz => Box::new(BufReader::with_capacity(1 << 20, xz2::read::XzDecoder::new(file))),
        Format::TarZst => Box::new(BufReader::with_capacity(
            1 << 20,
            zstd::Decoder::with_buffer(file).map_err(err)?,
        )),
        _ => return Err("tar 형식이 아닙니다".into()),
    };
    Ok(r)
}

fn list_tar(path: &Path, format: Format) -> ZResult<Vec<Entry>> {
    let mut ar = tar::Archive::new(tar_reader(path, format)?);
    let mut out = Vec::new();
    for e in ar.entries().map_err(err)? {
        let e = e.map_err(err)?;
        let h = e.header();
        let name = e.path().map_err(err)?.to_string_lossy().into_owned();
        let is_dir = h.entry_type().is_dir();
        out.push(Entry {
            name: if is_dir && !name.ends_with('/') {
                format!("{name}/")
            } else {
                name
            },
            size: h.size().unwrap_or(0),
            compressed: 0,
            modified: h.mtime().unwrap_or(0) as i64,
            is_dir,
            method: format.label().into(),
            encrypted: false,
        });
    }
    Ok(out)
}

fn single_inner_name(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = match split_part(path) {
        Some((base, _)) => base.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or(name),
        None => name,
    };
    // 소문자 변환 길이가 달라지는 문자(켈빈 기호 등)에서 바이트 슬라이스가
    // 패닉 나지 않게, 접미사는 ASCII 대소문자 무시로만 떼어낸다.
    for ext in [".gz", ".bz2", ".xz", ".zst"] {
        if name.len() > ext.len() && name[name.len() - ext.len()..].eq_ignore_ascii_case(ext) {
            return name[..name.len() - ext.len()].to_string();
        }
    }
    name
}

fn single_entry(path: &Path, format: Format) -> ZResult<Entry> {
    let meta = std::fs::metadata(path).map_err(err)?;
    // 풀린 크기는 실제로 세어 본다 (헤더만으로는 xz/zst에서 못 얻음). 큰 파일이면 느릴 수 있어 상한 없이 정확히.
    let mut dec = single_decoder(path, format)?;
    let mut buf = [0u8; 65536];
    let mut size = 0u64;
    loop {
        let n = dec.read(&mut buf).map_err(err)?;
        if n == 0 {
            break;
        }
        size += n as u64;
    }
    Ok(Entry {
        name: single_inner_name(path),
        size,
        compressed: meta.len(),
        modified: meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0),
        is_dir: false,
        method: format.label().into(),
        encrypted: false,
    })
}

fn single_decoder(path: &Path, format: Format) -> ZResult<Box<dyn Read>> {
    let file = open_reader(path)?;
    let r: Box<dyn Read> = match format {
        Format::Gz => Box::new(flate2::read::MultiGzDecoder::new(file)),
        Format::Bz2 => Box::new(bzip2::read::MultiBzDecoder::new(file)),
        Format::Xz => Box::new(xz2::read::XzDecoder::new(file)),
        Format::Zst => Box::new(zstd::Decoder::new(file).map_err(err)?),
        _ => return Err("단일 파일 형식이 아닙니다".into()),
    };
    Ok(r)
}

// ---------- 풀기 (묻지 않고 덮어쓰기) ----------

pub fn extract(path: &Path, selected: Option<Vec<String>>, dest: &Path) -> ZResult<ExtractResult> {
    extract_inner(path, selected, dest, None, &None, "")
}
pub fn extract_with_progress(path: &Path, selected: Option<Vec<String>>, dest: &Path, job: Job) -> ZResult<ExtractResult> {
    extract_inner(path, selected, dest, None, &job, "")
}

/// 슬롯/단축키/드래그용 풀기: 중복 폴더를 만들지 않는다.
/// - 전체 풀기인데 최상위 폴더가 하나뿐이면 그 폴더는 만들지 않고 내용만 푼다.
///   (예: bufflozip.zip 안이 bufflozip/... 뿐이면 dest/bufflozip/...가 아니라 dest/... )
/// - 선택 풀기면 선택 항목들의 공통 부모 폴더를 벗긴다.
///   (예: bufflozip/crates/ 선택 -> dest/crates/, bufflozip/README.md -> dest/README.md)
/// - 루트 폴더 하나만 선택하면 그 안 내용만 푼다.
pub fn extract_smart(
    path: &Path,
    selected: Option<Vec<String>>,
    dest: &Path,
) -> ZResult<ExtractResult> {
    let strip = smart_strip_prefix(path, &selected);
    extract_inner(path, selected, dest, strip, &None, "")
}
pub fn extract_smart_with_progress(
    path: &Path,
    selected: Option<Vec<String>>,
    dest: &Path,
    job: Job,
) -> ZResult<ExtractResult> {
    let strip = smart_strip_prefix(path, &selected);
    extract_inner(path, selected, dest, strip, &job, "")
}

/// 암호 포함 스마트 풀기: zip은 AES-256, 7z/rar 등은 외부 도구에 암호를 넘긴다.
pub fn extract_with_password(
    path: &Path,
    selected: Option<Vec<String>>,
    dest: &Path,
    password: &str,
) -> ZResult<ExtractResult> {
    let strip = smart_strip_prefix(path, &selected);
    extract_inner(path, selected, dest, strip, &None, password)
}

fn parent_components(name: &str) -> Vec<String> {
    let norm = name.replace('\\', "/");
    let trimmed = norm.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(i) => trimmed[..i]
            .split('/')
            .filter(|c| !c.is_empty())
            .map(|c| c.to_string())
            .collect(),
        None => Vec::new(),
    }
}

fn smart_strip_prefix(path: &Path, selected: &Option<Vec<String>>) -> Option<String> {
    let info = list(path).ok()?;
    let filter: Option<HashSet<String>> = selected.clone().map(|v| v.into_iter().collect());
    let wanted_entries: Vec<&Entry> = info
        .entries
        .iter()
        .filter(|e| wanted(&filter, &e.name))
        .collect();
    if wanted_entries.is_empty() || wanted_entries.iter().all(|e| e.is_dir) {
        // 빈 폴더만이면 벗기지 않는다 (폴더 자체가 결과물)
        if selected.as_ref().map(|v| v.len()) != Some(1) {
            return None;
        }
    }
    if let Some(sel) = selected {
        if sel.is_empty() {
            return None;
        }
        // 루트 폴더 하나만 선택: 내용만
        if sel.len() == 1 {
            let name = sel[0].replace('\\', "/");
            let trimmed = name.trim_end_matches('/');
            if !trimmed.contains('/')
                && wanted_entries
                    .iter()
                    .any(|e| !e.is_dir && e.name.starts_with(&format!("{trimmed}/")))
            {
                return Some(format!("{trimmed}/"));
            }
        }
        // 선택 항목들의 공통 부모 벗기기
        let mut common = parent_components(&sel[0]);
        for name in &sel[1..] {
            let parent = parent_components(name);
            let mut i = 0;
            while i < common.len() && i < parent.len() && common[i] == parent[i] {
                i += 1;
            }
            common.truncate(i);
            if common.is_empty() {
                break;
            }
        }
        if !common.is_empty() {
            return Some(format!("{}/", common.join("/")));
        }
        return None;
    }
    // 전체 풀기: 최상위 폴더 하나뿐이면 내용만
    let mut top: Option<String> = None;
    for e in &wanted_entries {
        let norm = e.name.replace('\\', "/");
        let Some(slash) = norm.find('/') else {
            return None; // 루트 파일이 있으면 구조 유지
        };
        let first = &norm[..slash];
        if first.is_empty() {
            return None;
        }
        match &top {
            None => top = Some(first.to_string()),
            Some(t) if t == first => {}
            _ => return None,
        }
    }
    top.map(|t| format!("{t}/"))
}

/// rel 경로에서 strip 접두사(컴포넌트 단위)를 벗긴다. 벗긴 뒤 비면 None.
fn strip_rel(rel: &Path, strip: &Option<String>) -> Option<PathBuf> {
    let Some(prefix) = strip else {
        return Some(rel.to_path_buf());
    };
    let prefix_path = Path::new(prefix.trim_end_matches('/'));
    match rel.strip_prefix(prefix_path) {
        Ok(rest) if rest.as_os_str().is_empty() => None,
        Ok(rest) => Some(rest.to_path_buf()),
        Err(_) => Some(rel.to_path_buf()),
    }
}

fn extract_inner(
    path: &Path,
    selected: Option<Vec<String>>,
    dest: &Path,
    strip: Option<String>,
    job: &Job,
    password: &str,
) -> ZResult<ExtractResult> {
    let normalized = first_part_path(path);
    let path = normalized.as_path();
    let format = detect(path)?;
    if format == Format::Zip && split_part(path).is_some() {
        return Err("분할 zip은 풀 수 없습니다. tar.zst 분할 조각(.001)을 여세요".into());
    }
    if let Ok(info) = list_with_password(path, password) {
        let report = bomb_report(&info, archive_bytes(path));
        if report.level == "위험" {
            return Err(format!("압축 폭탄 의심으로 풀기를 멈췄어요: {}", report.warnings.join(", ")));
        }
    }
    std::fs::create_dir_all(dest).map_err(err)?;
    let filter: Option<HashSet<String>> = selected.map(|v| v.into_iter().collect());
    if let Some(j) = job {
        // 전체 크기(풀린 뒤 바이트)를 먼저 알아야 진행율/예상시간이 나온다.
        // 7z/rar(External)는 목록이 비쌀 수 있어 전체를 모름(0)으로 둔다.
        if !format.is_external() {
            if let Ok(info) = list(path) {
                let wanted_entries: Vec<&Entry> = info.entries.iter()
                    .filter(|e| !e.is_dir && wanted(&filter, &e.name)).collect();
                j.set_total(wanted_entries.iter().map(|e| e.size).sum(), wanted_entries.len());
            }
        }
    }
    let (files, bytes) = match format {
        Format::Zip if !password.is_empty() => extract_zip_password_inner(path, &filter, dest, &strip, password)?,
        Format::Zip => extract_zip(path, &filter, dest, &strip, job)?,
        f if f.is_tar_family() => extract_tar(path, f, &filter, dest, &strip, job)?,
        f if f.is_single() => {
            let name = single_inner_name(path);
            if wanted(&filter, &name) {
                let rel = safe_rel(&name).ok_or_else(||
                    format!("풀 파일 이름을 알 수 없어요: {}", path.display()))?;
                let out_path = dest.join(&rel);
                ensure_safe_parent(dest, &out_path).map_err(err)?;
                let mut dec = single_decoder(path, f)?;
                let n = write_overwrite_job(&out_path, &mut dec, job, &name)
                    .map_err(|e| format!("{name}: {e}"))?;
                (1, n)
            } else {
                (0, 0)
            }
        }
        f if f.is_external() => extract_external(path, &filter, dest, &strip, password)?,
        _ => unreachable!(),
    };
    Ok(ExtractResult {
        files,
        bytes,
        dest: dest.to_string_lossy().into_owned(),
        threads: thread_count(),
        stripped: strip.unwrap_or_default(),
    })
}

fn extract_zip(
    path: &Path,
    filter: &Option<HashSet<String>>,
    dest: &Path,
    strip: &Option<String>,
    job: &Job,
) -> ZResult<(usize, u64)> {
    struct Job {
        index: usize,
        name: String,
        out_path: PathBuf,
        modified: i64,
        mode: u32,
        is_symlink: bool,
    }
    let mut jobs: Vec<Job> = Vec::new();
    let mut dirs: Vec<PathBuf> = Vec::new();
    {
        let file = File::open(path).map_err(err)?;
        let mut ar = zip::ZipArchive::new(file).map_err(err)?;
        for i in 0..ar.len() {
            let f = ar.by_index_raw(i).map_err(err)?;
            let name = f.name().to_string();
            if !wanted(filter, &name) {
                continue;
            }
            let Some(rel) = safe_rel(&name) else {
                continue;
            };
            let Some(rel) = strip_rel(&rel, strip) else {
                continue;
            };
            let out_path = dest.join(&rel);
            if f.is_dir() {
                dirs.push(out_path);
                continue;
            }
            let is_symlink = f.unix_mode()
                .map(|m| m & 0o170000 == 0o120000).unwrap_or(false);
            jobs.push(Job {
                index: i,
                name,
                out_path,
                modified: zip_modified(&f),
                mode: f.unix_mode().unwrap_or(0),
                is_symlink,
            });
        }
    }
    // 같은 출력 경로가 여러 번 나오면(중복 이름, a/b와 a\b 등) 마지막 것만
    // 남긴다. 병렬로 같은 파일을 동시에 쓰면 내용이 섞인다.
    // 파일과 그 아래 경로가 함께 있으면 나중에 온 쪽을 남긴다.
    let mut kept: Vec<Job> = Vec::new();
    let mut kept_paths: HashSet<PathBuf> = HashSet::new();
    let mut kept_ancestors: HashSet<PathBuf> = HashSet::new();
    for job in jobs.into_iter().rev() {
        if kept_paths.contains(&job.out_path) || kept_ancestors.contains(&job.out_path) {
            continue;
        }
        if job.out_path.ancestors().skip(1).any(|a| kept_paths.contains(a)) {
            continue;
        }
        let mut anc = job.out_path.parent().map(|p| p.to_path_buf());
        while let Some(a) = anc {
            if !kept_ancestors.insert(a.clone()) { break; }
            anc = a.parent().map(|p| p.to_path_buf());
        }
        kept_paths.insert(job.out_path.clone());
        kept.push(job);
    }
    kept.reverse();
    let jobs = kept;
    // 폴더를 먼저 안전하게 만들어 둔다 (심볼릭 링크 중간 경로 차단).
    // 폴더마다 전체 작업을 훑으면 폴더 수 x 파일 수 (실제 /usr/lib/python3
    // 압축에서 4,311 x 38,835)라, 작업 경로와 그 조상을 집합으로 만든다.
    let job_paths: HashSet<&Path> = jobs.iter().map(|j| j.out_path.as_path()).collect();
    for d in &dirs {
        if d.ancestors().any(|a| job_paths.contains(a)) {
            continue;
        }
        ensure_safe_parent(dest, &d.join(".keep")).map_err(err)?;
        if let Ok(md) = std::fs::symlink_metadata(d) {
            if md.file_type().is_symlink() {
                std::fs::remove_file(d).map_err(err)?;
            }
        }
        std::fs::create_dir_all(d).map_err(err)?;
    }
    for job in &jobs {
        ensure_safe_parent(dest, &job.out_path).map_err(err)?;
    }
    // 스레드마다 압축을 한 번만 열어 자기 몫을 처리한다. 파일마다 열면
    // 중앙 디렉터리를 파일 수만큼 다시 읽어 O(n^2)이 된다.
    let threads = thread_count().max(1);
    let chunk = jobs.len().div_ceil(threads).max(1);
    let progress_job = job.clone();
    let dest_owned = dest.to_path_buf();
    let results: Vec<ZResult<(usize, u64)>> = jobs
        .par_chunks(chunk)
        .map(|chunk_jobs| -> ZResult<(usize, u64)> {
            let file = File::open(path).map_err(err)?;
            let mut ar = zip::ZipArchive::new(file).map_err(err)?;
            let mut total = 0u64;
            let mut made = 0usize;
            for job in chunk_jobs {
                let mut f = ar.by_index(job.index)
                    .map_err(|e| format!("{}: {e}", job.name))?;
                if job.is_symlink {
                    // 대상이 풀기 폴더 안으로만 풀리는 상대 링크만 다시
                    // 만든다. 절대/밖으로 나가는 링크는 만들지 않는다.
                    let mut target = String::new();
                    f.by_ref().take(64 * 1024).read_to_string(&mut target)
                        .map_err(|e| format!("{}: {e}", job.name))?;
                    let target = PathBuf::from(target.trim_end_matches('\0'));
                    if symlink_target_safe(&dest_owned, &job.out_path, &target) {
                        create_symlink_at(&job.out_path, &target)
                            .map_err(|e| format!("{}: {e}", job.name))?;
                        total += target.to_string_lossy().len() as u64;
                        made += 1;
                    }
                    if let Some(j) = &progress_job { j.file_done(); }
                    continue;
                }
                let n = write_overwrite_job(&job.out_path, &mut f, &progress_job, &job.name)
                    .map_err(|e| format!("{}: {e}", job.name))?;
                set_mode(&job.out_path, job.mode);
                set_mtime(&job.out_path, job.modified);
                total += n;
                made += 1;
            }
            Ok((made, total))
        })
        .collect();
    let mut bytes = 0u64;
    let mut files = 0usize;
    for r in results {
        let (made, n) = r?;
        files += made;
        bytes += n;
    }
    Ok((files, bytes))
}

fn extract_tar(
    path: &Path,
    format: Format,
    filter: &Option<HashSet<String>>,
    dest: &Path,
    strip: &Option<String>,
    job: &Job,
) -> ZResult<(usize, u64)> {
    let mut ar = tar::Archive::new(tar_reader(path, format)?);
    let mut files = 0usize;
    let mut bytes = 0u64;
    for e in ar.entries().map_err(err)? {
        let mut e = e.map_err(err)?;
        let name = e.path().map_err(err)?.to_string_lossy().into_owned();
        let is_dir = e.header().entry_type().is_dir();
        let check_name = if is_dir && !name.ends_with('/') {
            format!("{name}/")
        } else {
            name.clone()
        };
        if !wanted(filter, &check_name) {
            continue;
        }
        let Some(rel) = safe_rel(&name) else {
            continue;
        };
        let Some(rel) = strip_rel(&rel, strip) else {
            continue;
        };
        let out_path = dest.join(&rel);
        if is_dir {
            ensure_safe_parent(dest, &out_path.join(".keep")).map_err(err)?;
            if let Ok(md) = std::fs::symlink_metadata(&out_path) {
                if md.file_type().is_symlink() {
                    std::fs::remove_file(&out_path).map_err(err)?;
                }
            }
            std::fs::create_dir_all(&out_path).map_err(err)?;
            continue;
        }
        // 심볼릭 링크는 대상이 풀기 폴더 안으로만 풀릴 때만 다시
        // 만든다 (절대/밖으로 나가는 링크와 하드 링크는 건너뜀).
        // GNU sparse('S')는 큰 희소 파일(VM 이미지 등)이 tar에 들어가는
        // 형태라 파일로 취급해야 한다. 안 그러면 풀 때 조용히 건너뛴다.
        let et = e.header().entry_type();
        if et.is_symlink() {
            if let Some(target) = e.link_name().map_err(err)? {
                if symlink_target_safe(dest, &out_path, &target) {
                    ensure_safe_parent(dest, &out_path).map_err(err)?;
                    create_symlink_at(&out_path, &target)
                        .map_err(|e| format!("{name}: {e}"))?;
                    bytes += target.to_string_lossy().len() as u64;
                    files += 1;
                }
            }
            if let Some(j) = job { j.file_done(); }
            continue;
        }
        if !et.is_file() && !et.is_gnu_sparse() {
            continue;
        }
        let modified = e.header().mtime().unwrap_or(0) as i64;
        let mode = e.header().mode().unwrap_or(0);
        ensure_safe_parent(dest, &out_path).map_err(err)?;
        bytes += write_overwrite_job(&out_path, &mut e, job, &name)
            .map_err(|e| format!("{name}: {e}"))?;
        set_mode(&out_path, mode);
        set_mtime(&out_path, modified);
        files += 1;
    }
    Ok((files, bytes))
}

// ---------- 만들기 ----------

/// 입력 파일/폴더들을 dest 압축으로 만든다. 같은 이름이 있으면 덮어쓴다.
/// 입력 폴더는 폴더째, 파일은 이름만 들어간다.
pub fn create(dest: &Path, inputs: &[PathBuf]) -> ZResult<ExtractResult> {
    create_with_progress(dest, inputs, None)
}
pub fn create_with_progress(dest: &Path, inputs: &[PathBuf], job: Job) -> ZResult<ExtractResult> {
    create_with_options(dest, inputs, job, CreateOptions::default())
}
pub fn create_with_options(dest: &Path, inputs: &[PathBuf], job: Job, options: CreateOptions) -> ZResult<ExtractResult> {
    // dest에 .001이 붙어 와도 기준 이름으로 만든다.
    let dest_owned = match split_part(dest) { Some((base, _)) => base, None => dest.to_path_buf() };
    let dest = dest_owned.as_path();
    let format = create_format(dest)?;
    if !matches!(options.level, 1 | 3 | 9) {
        return Err("압축 수준은 1, 3, 9 중 하나여야 합니다".into());
    }
    if options.split_bytes > 0 && format != Format::TarZst {
        return Err("분할 저장은 tar.zst에서만 됩니다. 형식을 tar.zst로 바꾸세요".into());
    }
    if inputs.is_empty() {
        return Err("압축할 파일이 없습니다".into());
    }
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(err)?;
        }
    }
    // 입력에 dest 자신이 섞이면 제외
    let dest_canon = dest.canonicalize().ok();
    let inputs: Vec<PathBuf> = inputs
        .iter()
        .filter(|p| match (&dest_canon, p.canonicalize().ok()) {
            (Some(d), Some(c)) => d != &c,
            _ => true,
        })
        .cloned()
        .collect();
    if inputs.is_empty() {
        return Err("압축할 파일이 없습니다".into());
    }
    let tmp = tmp_sibling(dest);
    let mut exclude: Vec<PathBuf> = Vec::new();
    for cand in [dest.to_path_buf(), tmp.clone(),
                 PathBuf::from(format!("{}.plain-tar", tmp.display()))] {
        if let Ok(c) = cand.canonicalize() { exclude.push(c); }
        for i in 1..=999 {
            let part = split_part_path(&cand, i);
            if let Ok(c) = part.canonicalize() { exclude.push(c); } else if i > 1 && !part.exists() {
                // 조각이 끊긴 뒤의 옛 조각도 제외 대상에 넣는다
                continue;
            }
        }
    }
    let ctx = ExpandCtx { exclude, patterns: options.exclude_patterns.clone() };
    // 제외/중복 검사를 먼저 한다 (실패하면 결과 파일을 건드리지 않음).
    let checked = expand_inputs(&inputs, &ctx)?;
    if checked.iter().all(|(_, _, is_dir)| *is_dir) && !checked.is_empty()
        && inputs.iter().all(|i| !i.is_dir()) {
        return Err("제외 패턴 때문에 압축할 파일이 없습니다".into());
    }
    if checked.is_empty() {
        return Err("제외 패턴 때문에 압축할 파일이 없습니다".into());
    }
    if let Some(j) = &job {
        if let Ok(items) = expand_inputs(&inputs, &ctx) {
            let file_items: Vec<&(PathBuf, String, bool)> = items.iter().filter(|(_, _, d)| !d).collect();
            let total: u64 = file_items.iter()
                .map(|(disk, _, _)| std::fs::symlink_metadata(disk).map(|m| m.len()).unwrap_or(0)).sum();
            // tar.gz/bz2는 plain tar를 만든 뒤 다시 압축하는 2단계라 전체를 2배로 잡는다.
            let total = if matches!(format, Format::TarGz | Format::TarBz2) { total * 2 } else { total };
            j.set_total(total, file_items.len());
        }
    }
    // tar.zst 옵션(분할/수준/건너뛰기)은 전용 경로로 만든다.
    let use_zst_options = format == Format::TarZst
        && (options.split_bytes > 0 || options.level != 3 || options.skip_compressed);
    if options.each_folder {
        return create_each_folder(dest, &inputs, &job, &options);
    }
    if format == Format::SevenZip {
        return create_7z(dest, &inputs, &options, &ctx);
    }
    let result = if format == Format::Zip && !options.password.is_empty() {
        create_zip_aes(&tmp, &inputs, &job, &options.password, &ctx).map(|(files, bytes)| (files, bytes, vec![tmp.clone()]))
    } else if use_zst_options {
        create_tar_zst_options(&tmp, &inputs, &job, options.clone(), &ctx)
            .map(|(files, bytes, parts)| (files, bytes, parts))
    } else {
        match format {
            Format::Zip => create_zip(&tmp, &inputs, &job, &ctx),
            f => create_tar(&tmp, &inputs, f, &job, &ctx),
        }.map(|(files, bytes)| (files, bytes, vec![tmp.clone()]))
    };
    let (files, bytes, tmp_parts) = match result {
        Ok(r) => r,
        Err(e) => {
            // 취소/실패하면 임시 조각을 전부 지운다 (결과 파일 안 남김).
            let _ = std::fs::remove_file(&tmp);
            for i in 1..=999 { let _ = std::fs::remove_file(split_part_path(&tmp, i)); }
            return Err(e);
        }
    };
    // 성공했을 때만 옛 결과(기준 파일 + 옛 조각)를 지우고 새것으로 바꾼다.
    let _ = std::fs::remove_file(dest);
    for i in 1..=999 {
        let old = split_part_path(dest, i);
        if old.exists() { let _ = std::fs::remove_file(&old); }
    }
    invalidate_list_cache(dest);
    let split = options.split_bytes > 0;
    let mut first_dest = dest.to_path_buf();
    for (i, part) in tmp_parts.iter().enumerate() {
        let target = if split { split_part_path(dest, i + 1) } else { dest.to_path_buf() };
        if i == 0 { first_dest = target.clone(); }
        std::fs::rename(part, &target).map_err(err)?;
    }
    Ok(ExtractResult {
        files,
        bytes,
        dest: first_dest.to_string_lossy().into_owned(),
        threads: thread_count(),
        stripped: String::new(),
    })
}

fn tmp_sibling(dest: &Path) -> PathBuf {
    let name = dest
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "archive".into());
    dest.with_file_name(format!(".{name}.bufflozip-tmp"))
}

/// 입력 펼치기 맥락: 결과 파일 자신(입력 폴더 안에 있어도 재귀 포함 방지)과
/// 제외 패턴(폴더 안쪽까지 적용).
#[derive(Clone, Default)]
struct ExpandCtx {
    exclude: Vec<PathBuf>,
    patterns: Vec<String>,
}
impl ExpandCtx {
    fn is_excluded(&self, disk: &Path, arc: &str) -> bool {
        if let Ok(canon) = disk.canonicalize() {
            if self.exclude.iter().any(|e| e == &canon) {
                return true;
            }
        }
        excluded_by_pattern(arc, &self.patterns)
    }
}

fn excluded_by_pattern(arc: &str, patterns: &[String]) -> bool {
    let arc = arc.trim_end_matches('/');
    patterns.iter().any(|pat| {
        let pat = pat.trim().trim_end_matches('/');
        if pat.is_empty() {
            return false;
        }
        if pat.contains('/') {
            glob_match(pat, arc)
                || arc.split('/').enumerate().any(|(i, _)| {
                    let sub: Vec<&str> = arc.split('/').skip(i).collect();
                    glob_match(pat, &sub.join("/"))
                })
        } else {
            arc.split('/').any(|comp| glob_match(pat, comp))
        }
    })
}

/// (디스크 경로, 압축 안 이름) 목록으로 펼친다.
fn expand_inputs(inputs: &[PathBuf], ctx: &ExpandCtx) -> ZResult<Vec<(PathBuf, String, bool)>> {
    let mut out = Vec::new();
    for input in inputs {
        if std::fs::symlink_metadata(input).is_err() {
            return Err(format!("없는 파일입니다: {}", input.display()));
        }
        let base = input
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .ok_or_else(|| format!("이름을 알 수 없습니다: {}", input.display()))?;
        if symlink_target_of(input).is_some() {
            // 링크 자체를 저장한다 (대상이 폴더여도 따라가지 않음).
            if !ctx.is_excluded(input, &base) {
                out.push((input.clone(), base, false));
            }
        } else if input.is_dir() {
            if !ctx.is_excluded(input, &format!("{base}/")) {
                out.push((input.clone(), format!("{base}/"), true));
            }
            for e in walkdir::WalkDir::new(input).sort_by_file_name() {
                let e = e.map_err(err)?;
                if e.path() == input.as_path() {
                    continue;
                }
                let rel = e.path().strip_prefix(input).map_err(err)?;
                let arc = format!("{base}/{}", rel.to_string_lossy().replace('\\', "/"));
                let arc_dir = format!("{arc}/");
                if e.file_type().is_dir() {
                    if !ctx.is_excluded(e.path(), &arc_dir) {
                        out.push((e.path().to_path_buf(), arc_dir, true));
                    }
                } else if e.file_type().is_file() || e.file_type().is_symlink() {
                    // 심볼릭 링크도 링크 자체로 저장한다. 예전에는 조용히
                    // 빠져서 링크가 많은 폴더(/usr/share 등)를 압축하면
                    // 수천 개가 사라졌다.
                    if !ctx.is_excluded(e.path(), &arc) {
                        out.push((e.path().to_path_buf(), arc, false));
                    }
                }
            }
        } else {
            if !ctx.is_excluded(input, &base) {
                out.push((input.clone(), base, false));
            }
        }
    }
    // 같은 압축 안 이름이 두 번 들어가면 어느 쪽이 남는지 알 수 없으므로 막는다.
    let mut seen: HashSet<&str> = HashSet::new();
    let mut dups: Vec<String> = Vec::new();
    for (_, arc, _) in &out {
        if !seen.insert(arc.as_str()) && !dups.contains(arc) {
            dups.push(arc.clone());
        }
    }
    if !dups.is_empty() {
        return Err(format!(
            "같은 이름이 여러 번 들어갑니다: {}. 이름을 바꾸거나 하나만 선택하세요",
            dups.join(", ")));
    }
    Ok(out)
}

fn zip_file_options(disk: &Path) -> zip::write::SimpleFileOptions {
    // 링크는 대상이 아니라 링크 자체의 크기/시각을 쓴다.
    let meta = std::fs::symlink_metadata(disk).ok();
    // 4GB 근처/이상 파일은 zip64를 켜야 한다. 안 켜면 zip 라이브러리가
    // 4GB를 넘는 순간 "Large file option has not been set"으로 중단한다.
    // 압축 후 크기가 원본보다 조금 커질 수 있어 여유를 두고 켠다.
    let large = meta.as_ref().map(|m| m.len() >= 0xF000_0000).unwrap_or(false);
    let mut opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(large);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Some(m) = &meta {
            opts = opts.unix_permissions(m.permissions().mode() & 0o777);
        }
    }
    if let Some(m) = &meta {
        if let Ok(t) = m.modified() {
            if let Ok(d) = t.duration_since(std::time::UNIX_EPOCH) {
                if let Some(dt) = unix_to_zip_dt(d.as_secs() as i64) {
                    opts = opts.last_modified_time(dt);
                }
            }
        }
    }
    opts
}

/// dest 옆에 만드는 임시 폴더 (병렬 압축 조각용). 끝나면 지운다.
fn fragment_dir(dest: &Path) -> ZResult<PathBuf> {
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = parent.join(format!(".bufflozip-frag-{}", uniq()));
    std::fs::create_dir_all(&dir).map_err(err)?;
    Ok(dir)
}

fn create_zip(dest: &Path, inputs: &[PathBuf], job: &Job, ctx: &ExpandCtx) -> ZResult<(usize, u64)> {
    let items = expand_inputs(inputs, ctx)?;
    // 스레드마다 파일 묶음을 조각 zip으로 압축하고(멀티코어), 마지막에
    // 압축된 상태 그대로 이어 붙인다(raw copy라 다시 압축 안 함).
    // 예전에는 파일마다 조각 zip을 만들어 수만 개 작은 파일에서
    // 조각 파일 생성/삭제만으로 시스템 zip보다 2.5배 느렸다
    // (실측 /usr/lib/python3 41,574개: 50.9초 vs 시스템 zip 19.7초).
    let frag_dir = fragment_dir(dest)?;
    let result = (|| -> ZResult<(usize, u64)> {
        // 4GB 근처/이상 파일은 조각 raw copy를 쓰지 않는다.
        // zip 라이브러리의 raw_copy_file은 zip64 크기 필드를 0으로 남겨
        // 목록 크기가 0이 되고 다른 도구에서도 깨져 보인다.
        // 큰 파일은 마지막 조립 때 최종 zip에 직접 스트리밍으로 넣는다.
        let is_large = |disk: &Path| {
            symlink_target_of(disk).is_none()
                && std::fs::metadata(disk).map(|m| m.len() >= 0xF000_0000).unwrap_or(false)
        };
        let mut file_items: Vec<(usize, u64)> = items
            .iter()
            .enumerate()
            .filter(|(_, (disk, _, is_dir))| !is_dir && !is_large(disk) && symlink_target_of(disk).is_none())
            .map(|(i, (disk, _, _))| (i, std::fs::metadata(disk).map(|m| m.len()).unwrap_or(0)))
            .collect();
        // 큰 파일부터 묶음에 번갈아 넣어 스레드 부하를 고르게 한다.
        file_items.sort_by(|a, b| b.1.cmp(&a.1));
        let bin_count = file_items.len().min(thread_count().max(1) * 8).max(1);
        let mut bins: Vec<Vec<usize>> = vec![Vec::new(); bin_count];
        for (n, (i, _)) in file_items.iter().enumerate() {
            bins[n % bin_count].push(*i);
        }
        let progress_job = job.clone();
        let fragments: Vec<ZResult<(PathBuf, Vec<usize>, u64)>> = bins
            .par_iter()
            .enumerate()
            .map(|(bin, idxs)| {
                let frag = frag_dir.join(format!("{bin}.zip"));
                let file = File::create(&frag).map_err(err)?;
                let mut zw = zip::ZipWriter::new(file);
                let mut bytes = 0u64;
                for &i in idxs {
                    let (disk, arc, _) = &items[i];
                    zw.start_file(arc, zip_file_options(disk)).map_err(err)?;
                    let mut f = File::open(disk).map_err(err)?;
                    bytes += copy_stream_job(&mut f, &mut zw, &progress_job, arc).map_err(err)?;
                    if let Some(j) = &progress_job { j.file_done(); }
                }
                zw.finish().map_err(err)?;
                Ok((frag, idxs.clone(), bytes))
            })
            .collect();
        // 항목 -> (조각 파일, 조각 안 순서)
        let mut frag_map: HashMap<usize, (PathBuf, usize)> = HashMap::new();
        let mut bytes = 0u64;
        for r in fragments {
            let (frag, idxs, n) = r?;
            for (entry_idx, i) in idxs.into_iter().enumerate() {
                frag_map.insert(i, (frag.clone(), entry_idx));
            }
            bytes += n;
        }
        let file = File::create(dest).map_err(err)?;
        let mut zw = zip::ZipWriter::new(file);
        let mut files = 0usize;
        // 조각 압축은 한 번만 열어 재사용한다 (파일마다 열면 중앙
        // 디렉터리를 파일 수만큼 다시 읽는다).
        let mut frag_cache: HashMap<PathBuf, zip::ZipArchive<File>> = HashMap::new();
        for (i, (disk, arc, is_dir)) in items.iter().enumerate() {
            if *is_dir {
                zw.add_directory(arc, zip_file_options(disk)).map_err(err)?;
            } else if let Some(target) = symlink_target_of(disk) {
                // 조각 raw copy는 링크 모드(0o120000)를 일반 파일로
                // 바꿔 버려서, 링크는 조립 때 직접 넣는다.
                let target_s = target.to_string_lossy().into_owned();
                zw.add_symlink(arc, &target_s, zip_file_options(disk)).map_err(err)?;
                bytes += target_s.len() as u64;
                if let Some(j) = job { j.add_bytes(target_s.len() as u64); j.file_done(); }
                files += 1;
            } else if is_large(disk) {
                zw.start_file(arc, zip_file_options(disk)).map_err(err)?;
                let mut f = File::open(disk).map_err(err)?;
                bytes += copy_stream_job(&mut f, &mut zw, job, arc).map_err(err)?;
                if let Some(j) = job { j.file_done(); }
                files += 1;
            } else {
                let (frag, entry_idx) = frag_map.get(&i).ok_or("압축 조각이 없습니다")?;
                if !frag_cache.contains_key(frag) {
                    let frag_file = File::open(frag).map_err(err)?;
                    frag_cache.insert(frag.clone(), zip::ZipArchive::new(frag_file).map_err(err)?);
                }
                let frag_ar = frag_cache.get_mut(frag).unwrap();
                let entry = frag_ar.by_index(*entry_idx).map_err(err)?;
                zw.raw_copy_file(entry).map_err(err)?;
                files += 1;
            }
        }
        zw.finish().map_err(err)?;
        Ok((files, bytes))
    })();
    let _ = std::fs::remove_dir_all(&frag_dir);
    result
}

fn unix_to_zip_dt(secs: i64) -> Option<zip::DateTime> {
    if secs < 315532800 {
        return None; // 1980년 이전은 zip에 못 넣음
    }
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    // civil from days (Howard Hinnant)
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    zip::DateTime::from_date_and_time(
        y as u16,
        m as u8,
        d as u8,
        (rem / 3600) as u8,
        ((rem % 3600) / 60) as u8,
        (rem % 60) as u8,
    )
    .ok()
}

/// tar를 감싸는 압축 작성기. xz/zst는 인코더 자체 멀티스레드를 켠다.
/// (gz/bz2는 아래 parallel_compress_file로 조각 병렬 압축한다)
fn tar_writer(format: Format, file: File) -> ZResult<Box<dyn Write>> {
    let writer: Box<dyn Write> = match format {
        Format::Tar => Box::new(file),
        Format::TarGz => Box::new(flate2::write::GzEncoder::new(
            file,
            flate2::Compression::default(),
        )),
        Format::TarBz2 => Box::new(bzip2::write::BzEncoder::new(
            file,
            bzip2::Compression::default(),
        )),
        Format::TarXz => {
            let mut builder = xz2::stream::MtStreamBuilder::new();
            builder
                .threads(thread_count() as u32)
                .preset(6)
                .check(xz2::stream::Check::Crc64)
                .timeout_ms(300);
            let stream = builder.encoder().map_err(err)?;
            Box::new(xz2::write::XzEncoder::new_stream(file, stream))
        }
        Format::TarZst => {
            let mut enc = zstd::Encoder::new(file, 3).map_err(err)?;
            // 멀티스레드 압축 (zstdmt). 실패해도 단일 스레드로 계속한다.
            let _ = enc.multithread(effective_threads() as u32);
            Box::new(enc.auto_finish())
        }
        _ => return Err("tar 형식이 아닙니다".into()),
    };
    Ok(writer)
}

/// 큰 파일을 조각으로 나눠 코어마다 gzip/bzip2 멤버로 압축한 뒤 이어 붙인다.
/// gzip/bzip2는 멤버를 이어 붙인 파일이 표준이라 일반 도구로도 풀리고,
/// 우리 읽기도 MultiGzDecoder/MultiBzDecoder로 전부 읽는다.
fn parallel_compress_file(src: &Path, dest: &Path, format: Format, job: &Job) -> ZResult<()> {
    let size = std::fs::metadata(src).map_err(err)?.len();
    let threads = thread_count() as u64;
    let chunk = (size / (threads * 4)).max(4 * 1024 * 1024);
    let mut offsets: Vec<(u64, u64)> = Vec::new();
    let mut off = 0u64;
    loop {
        let len = chunk.min(size.saturating_sub(off));
        offsets.push((off, len));
        off += len;
        if off >= size {
            break;
        }
    }
    let frag_dir = fragment_dir(dest)?;
    let result = (|| -> ZResult<()> {
        if let Some(j) = job { j.set_current("압축 마무리 중…"); }
        let progress_job = job.clone();
        let fragments: Vec<ZResult<PathBuf>> = offsets
            .par_iter()
            .enumerate()
            .map(|(i, &(off, len))| {
                let frag = frag_dir.join(format!("{i}.part"));
                let mut input = File::open(src).map_err(err)?;
                input.seek(io::SeekFrom::Start(off)).map_err(err)?;
                let mut limited = input.take(len);
                let out = File::create(&frag).map_err(err)?;
                match format {
                    Format::TarGz => {
                        let mut enc =
                            flate2::write::GzEncoder::new(out, flate2::Compression::default());
                        copy_stream_job(&mut limited, &mut enc, &progress_job, "").map_err(err)?;
                        enc.finish().map_err(err)?;
                    }
                    Format::TarBz2 => {
                        let mut enc =
                            bzip2::write::BzEncoder::new(out, bzip2::Compression::default());
                        copy_stream_job(&mut limited, &mut enc, &progress_job, "").map_err(err)?;
                        enc.finish().map_err(err)?;
                    }
                    _ => return Err("조각 병렬 압축은 tar.gz/tar.bz2만 됩니다".into()),
                }
                Ok(frag)
            })
            .collect();
        let mut out = File::create(dest).map_err(err)?;
        for r in fragments {
            let frag = r?;
            let mut f = File::open(&frag).map_err(err)?;
            io::copy(&mut f, &mut out).map_err(err)?;
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&frag_dir);
    result
}

fn write_tar(dest: &Path, inputs: &[PathBuf], format: Format, job: &Job, ctx: &ExpandCtx) -> ZResult<(usize, u64)> {
    let file = File::create(dest).map_err(err)?;
    let mut builder = tar::Builder::new(tar_writer(format, file)?);
    let items = expand_inputs(inputs, ctx)?;
    let mut files = 0usize;
    let mut bytes = 0u64;
    for (disk, arc, is_dir) in &items {
        if *is_dir {
            let meta = std::fs::metadata(disk).map_err(err)?;
            let mut h = tar::Header::new_gnu();
            h.set_entry_type(tar::EntryType::Directory);
            h.set_size(0);
            h.set_mode(0o755);
            h.set_mtime(
                meta.modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0),
            );
            builder
                .append_data(&mut h, arc.trim_end_matches('/'), io::empty())
                .map_err(err)?;
        } else if let Some(target) = symlink_target_of(disk) {
            let meta = std::fs::symlink_metadata(disk).map_err(err)?;
            let mut h = tar::Header::new_gnu();
            h.set_entry_type(tar::EntryType::Symlink);
            h.set_size(0);
            h.set_mode(0o777);
            h.set_mtime(meta.modified().ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs()).unwrap_or(0));
            h.set_link_name(&target).map_err(err)?;
            h.set_cksum();
            builder.append_data(&mut h, arc, io::empty()).map_err(err)?;
            bytes += target.to_string_lossy().len() as u64;
            if let Some(j) = job { j.add_bytes(target.to_string_lossy().len() as u64); j.file_done(); }
            files += 1;
        } else {
            let mut f = File::open(disk).map_err(err)?;
            bytes += f.metadata().map(|m| m.len()).unwrap_or(0);
            if let Some(j) = job { j.set_current(arc); }
            // append_file은 &mut File만 받아 진행 보고를 못 넣는다.
            // 헤더를 직접 만들어 append_data로 흘려보낸다 (모드/시각 유지).
            let meta = f.metadata().map_err(err)?;
            let mut h = tar::Header::new_gnu();
            h.set_entry_type(tar::EntryType::Regular);
            h.set_size(meta.len());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                h.set_mode(meta.permissions().mode() & 0o777);
            }
            #[cfg(not(unix))]
            h.set_mode(0o644);
            h.set_mtime(meta.modified().ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs()).unwrap_or(0));
            h.set_cksum();
            let mut counting = CountingReader { inner: &mut f, job: job.clone() };
            builder.append_data(&mut h, arc, &mut counting).map_err(err)?;
            if let Some(j) = job { j.file_done(); }
            files += 1;
        }
    }
    builder.finish().map_err(err)?;
    // 감싼 압축 인코더까지 마무리한다 (zst auto_finish, xz/gz/bz2 flush).
    let mut writer = builder.into_inner().map_err(err)?;
    writer.flush().map_err(err)?;
    drop(writer);
    Ok((files, bytes))
}

fn create_tar(dest: &Path, inputs: &[PathBuf], format: Format, job: &Job, ctx: &ExpandCtx) -> ZResult<(usize, u64)> {
    if matches!(format, Format::TarGz | Format::TarBz2) {
        // 먼저 plain tar를 만들고 조각 병렬 압축한다 (멀티코어).
        let plain = PathBuf::from(format!("{}.plain-tar", dest.display()));
        let result = write_tar(&plain, inputs, Format::Tar, job, ctx)
            .and_then(|r| parallel_compress_file(&plain, dest, format, job).map(|_| r));
        let _ = std::fs::remove_file(&plain);
        result
    } else {
        write_tar(dest, inputs, format, job, ctx)
    }
}


// ---------- tar.zst 옵션: 분할 / 수준 1·3·9 / 압축된 파일 저장만 ----------

/// 이미 압축된 형식이라 다시 압축해도 줄지 않는 확장자.
pub fn is_already_compressed(name: &str) -> bool {
    let lower = name.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    matches!(ext,
        "zip" | "jar" | "war" | "7z" | "rar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "lz4"
        | "cab" | "dmg" | "wim" | "apk" | "deb" | "rpm" | "appimage" | "epub"
        | "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "pdf"
        | "mp4" | "mkv" | "avi" | "mov" | "webm" | "m4v" | "mp3" | "ogg" | "opus"
        | "flac" | "aac" | "m4a" | "wma"
        | "jpg" | "jpeg" | "png" | "gif" | "webp" | "avif" | "heic" | "heif"
        | "parquet" | "orc")
}

/// 조각 파일로 나눠 쓰는 작성기. 조각마다 limit 바이트를 넘지 않는다.
struct SplitWriter {
    base: PathBuf,
    limit: u64,
    index: usize,
    current: File,
    written: u64,
    parts: Vec<PathBuf>,
}
impl SplitWriter {
    fn new(base: &Path, limit: u64) -> ZResult<Self> {
        let first = split_part_path(base, 1);
        let current = File::create(&first).map_err(err)?;
        Ok(Self { base: base.to_path_buf(), limit, index: 1, current, written: 0, parts: vec![first] })
    }
    fn rotate(&mut self) -> io::Result<()> {
        self.current.flush()?;
        self.index += 1;
        let part = split_part_path(&self.base, self.index);
        self.current = File::create(&part)?;
        self.parts.push(part);
        self.written = 0;
        Ok(())
    }
}
impl Write for SplitWriter {
    fn write(&mut self, mut buf: &[u8]) -> io::Result<usize> {
        let total = buf.len();
        while !buf.is_empty() {
            if self.written >= self.limit { self.rotate()?; }
            let room = (self.limit - self.written) as usize;
            let n = room.min(buf.len());
            self.current.write_all(&buf[..n])?;
            self.written += n as u64;
            buf = &buf[n..];
        }
        Ok(total)
    }
    fn flush(&mut self) -> io::Result<()> { self.current.flush() }
}

enum OutputWriter {
    File(File),
    Split(SplitWriter),
}
impl Write for OutputWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self { OutputWriter::File(f) => f.write(buf), OutputWriter::Split(w) => w.write(buf) }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self { OutputWriter::File(f) => f.flush(), OutputWriter::Split(w) => w.flush() }
    }
}
impl OutputWriter {
    fn finish_parts(mut self, tmp: &Path) -> ZResult<Vec<PathBuf>> {
        self.flush().map_err(err)?;
        match self {
            OutputWriter::File(_) => Ok(vec![tmp.to_path_buf()]),
            OutputWriter::Split(w) => Ok(w.parts),
        }
    }
}

/// zstd 원본(raw) 블록 프레임 작성기: 압축 없이 저장만 한다.
/// 프레임 헤더 + 128KiB 이하 원본 블록들. 일반 zstd 디코더로 그대로 풀린다.
struct StoredFrameWriter {
    out: OutputWriter,
    buf: Vec<u8>,
    remaining: u64,
}
impl StoredFrameWriter {
    fn new(mut out: OutputWriter, content_len: u64) -> io::Result<Self> {
        // 매직 + 프레임 헤더: FCS 8바이트(0xC0), 창 128KiB(0x38), 내용 크기
        out.write_all(&[0x28, 0xB5, 0x2F, 0xFD, 0xC0, 0x38])?;
        out.write_all(&content_len.to_le_bytes())?;
        Ok(Self { out, buf: Vec::with_capacity(128 * 1024), remaining: content_len })
    }
    fn write_block(&mut self, data: &[u8], last: bool) -> io::Result<()> {
        // 블록 헤더 3바이트: 마지막 비트 | 종류 0(원본) | 크기 << 3
        let header = ((data.len() as u32) << 3) | if last { 1 } else { 0 };
        self.out.write_all(&header.to_le_bytes()[..3])?;
        self.out.write_all(data)
    }
    fn finish(mut self) -> io::Result<OutputWriter> {
        let buf = std::mem::take(&mut self.buf);
        self.write_block(&buf, true)?;
        self.out.flush()?;
        Ok(self.out)
    }
}
impl Write for StoredFrameWriter {
    fn write(&mut self, mut data: &[u8]) -> io::Result<usize> {
        let total = data.len();
        self.remaining = self.remaining.saturating_sub(total as u64);
        while !data.is_empty() {
            let room = 128 * 1024 - self.buf.len();
            let n = room.min(data.len());
            self.buf.extend_from_slice(&data[..n]);
            data = &data[n..];
            if self.buf.len() == 128 * 1024 {
                let buf = std::mem::take(&mut self.buf);
                self.write_block(&buf, false)?;
            }
        }
        Ok(total)
    }
    fn flush(&mut self) -> io::Result<()> { self.out.flush() }
}

fn tar_entry_len(arc: &str, size: u64, is_dir: bool) -> u64 {
    tar_entry_len_link(arc, size, is_dir, 0)
}

fn tar_entry_len_link(arc: &str, size: u64, is_dir: bool, link_len: usize) -> u64 {
    let mut len = 512u64;
    if arc.len() > 100 {
        len += 512 + (arc.len() as u64).div_ceil(512) * 512;
    }
    if link_len > 100 {
        // GNU longlink('K') 항목
        len += 512 + (link_len as u64).div_ceil(512) * 512;
    }
    if !is_dir && link_len == 0 {
        len += size.div_ceil(512) * 512;
    }
    len
}

fn write_tar_entry<W: Write>(w: &mut W, disk: &Path, arc: &str, is_dir: bool, job: &Job) -> ZResult<u64> {
    let link_target = if is_dir { None } else { symlink_target_of(disk) };
    let meta = std::fs::symlink_metadata(disk).map_err(err)?;
    // 긴 이름은 GNU longname('L') 항목으로 먼저 쓴다.
    if arc.len() > 100 {
        let mut h = tar::Header::new_gnu();
        h.set_entry_type(tar::EntryType::new(b'L'));
        h.set_size(arc.len() as u64);
        h.set_mode(0o644);
        h.set_mtime(0);
        h.set_path("././@LongLink").map_err(err)?;
        h.set_cksum();
        w.write_all(h.as_bytes()).map_err(err)?;
        w.write_all(arc.as_bytes()).map_err(err)?;
        let pad = (512 - arc.len() % 512) % 512;
        w.write_all(&vec![0u8; pad]).map_err(err)?;
    }
    let mut h = tar::Header::new_gnu();
    if arc.len() <= 100 {
        h.set_path(arc.trim_end_matches('/')).map_err(err)?;
    } else {
        let bytes = arc.as_bytes();
        h.as_mut_bytes()[..100].copy_from_slice(&bytes[..100]);
    }
    // 링크 대상이 100자를 넘으면 GNU longlink('K')로 먼저 쓴다.
    if let Some(target) = &link_target {
        let target_s = target.to_string_lossy();
        if target_s.len() > 100 {
            let mut lh = tar::Header::new_gnu();
            lh.set_entry_type(tar::EntryType::new(b'K'));
            lh.set_size(target_s.len() as u64);
            lh.set_mode(0o644);
            lh.set_mtime(0);
            lh.set_path("././@LongLink").map_err(err)?;
            lh.set_cksum();
            w.write_all(lh.as_bytes()).map_err(err)?;
            w.write_all(target_s.as_bytes()).map_err(err)?;
            let pad = (512 - target_s.len() % 512) % 512;
            w.write_all(&vec![0u8; pad]).map_err(err)?;
        }
    }
    h.set_entry_type(if is_dir {
        tar::EntryType::Directory
    } else if link_target.is_some() {
        tar::EntryType::Symlink
    } else {
        tar::EntryType::Regular
    });
    h.set_size(if is_dir || link_target.is_some() { 0 } else { meta.len() });
    if let Some(target) = &link_target {
        let target_s = target.to_string_lossy();
        if target_s.len() <= 100 {
            h.set_link_name(target).map_err(err)?;
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        h.set_mode(meta.permissions().mode() & 0o777);
    }
    #[cfg(not(unix))]
    h.set_mode(if is_dir { 0o755 } else { 0o644 });
    h.set_mtime(meta.modified().ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs()).unwrap_or(0));
    h.set_cksum();
    w.write_all(h.as_bytes()).map_err(err)?;
    if is_dir { return Ok(0); }
    if let Some(target) = &link_target {
        let n = target.to_string_lossy().len() as u64;
        if let Some(j) = job { j.add_bytes(n); j.file_done(); }
        return Ok(n);
    }
    if let Some(j) = job { j.set_current(arc); }
    let mut f = File::open(disk).map_err(err)?;
    let n = copy_stream_job(&mut f, w, job, arc).map_err(err)?;
    let pad = (512 - (meta.len() % 512)) % 512;
    if pad > 0 { w.write_all(&vec![0u8; pad as usize]).map_err(err)?; }
    if let Some(j) = job { j.file_done(); }
    Ok(n)
}

/// tar.zst 전용 만들기: 항목 묶음마다 zstd 프레임을 나눠,
/// 이미 압축된 파일 묶음은 원본 블록으로 저장만 하고 나머지는 수준대로 압축한다.
/// 출력은 분할 조각으로 나눠 쓸 수 있다. 돌려주는 조각은 임시 이름이다.
fn create_tar_zst_options(tmp: &Path, inputs: &[PathBuf], job: &Job, options: CreateOptions, ctx: &ExpandCtx)
    -> ZResult<(usize, u64, Vec<PathBuf>)>
{
    let items = expand_inputs(inputs, ctx)?;
    let mut out = if options.split_bytes > 0 {
        OutputWriter::Split(SplitWriter::new(tmp, options.split_bytes)?)
    } else {
        OutputWriter::File(File::create(tmp).map_err(err)?)
    };
    let mut files = 0usize;
    let mut bytes = 0u64;
    let mut i = 0usize;
    while i < items.len() {
        let stored_of = |idx: usize| {
            let (_, arc, is_dir) = &items[idx];
            options.skip_compressed && !is_dir && is_already_compressed(arc)
        };
        let stored = stored_of(i);
        // 같은 종류끼리 묶어 프레임 수를 줄인다 (압축 16MiB, 저장 64MiB까지).
        let cap: u64 = if stored { 64 * 1024 * 1024 } else { 16 * 1024 * 1024 };
        let mut group_end = i;
        let mut content_len = 0u64;
        while group_end < items.len() && stored_of(group_end) == stored {
            let (disk, arc, is_dir) = &items[group_end];
            let link_len = if *is_dir { 0 } else {
                symlink_target_of(disk).map(|t| t.to_string_lossy().len()).unwrap_or(0)
            };
            let size = if *is_dir || link_len > 0 { 0 } else {
                std::fs::metadata(disk).map(|m| m.len()).unwrap_or(0)
            };
            let entry_len = tar_entry_len_link(arc, size, *is_dir, link_len);
            if group_end > i && content_len + entry_len > cap { break; }
            content_len += entry_len;
            group_end += 1;
        }
        if stored {
            let mut w = StoredFrameWriter::new(out, content_len).map_err(err)?;
            for (disk, arc, is_dir) in &items[i..group_end] {
                let n = write_tar_entry(&mut w, disk, arc, *is_dir, job)?;
                if !is_dir { files += 1; bytes += n; }
            }
            out = w.finish().map_err(err)?;
        } else {
            let mut enc = zstd::Encoder::new(out, options.level).map_err(err)?;
            let _ = enc.multithread(effective_threads() as u32);
            for (disk, arc, is_dir) in &items[i..group_end] {
                let n = write_tar_entry(&mut enc, disk, arc, *is_dir, job)?;
                if !is_dir { files += 1; bytes += n; }
            }
            out = enc.finish().map_err(err)?;
        }
        i = group_end;
    }
    // tar 끝 표시(0 블록 2개)는 압축 프레임으로 마무리한다.
    let mut enc = zstd::Encoder::new(out, options.level).map_err(err)?;
    enc.write_all(&[0u8; 1024]).map_err(err)?;
    let out = enc.finish().map_err(err)?;
    let parts = out.finish_parts(tmp)?;
    Ok((files, bytes, parts))
}

// ---------- 추가 / 삭제 (다시 포장) ----------

/// 기존 압축에 파일 추가. 같은 이름은 새 것으로 교체.
pub fn add_files(archive: &Path, inputs: &[PathBuf]) -> ZResult<ArchiveInfo> {
    repack(archive, inputs, &[])
}

/// 선택 항목 삭제 (폴더면 그 아래 전부).
pub fn delete_entries(archive: &Path, names: &[String]) -> ZResult<ArchiveInfo> {
    repack(archive, &[], names)
}

fn repack(archive: &Path, add: &[PathBuf], delete: &[String]) -> ZResult<ArchiveInfo> {
    if split_part(archive).is_some() {
        return Err("분할 압축은 추가/삭제를 지원하지 않습니다. 풀어서 다시 압축하세요".into());
    }
    let format = detect(archive)?;
    if format.is_external() || format.is_single() {
        return Err("이 형식은 추가/삭제를 지원하지 않습니다 (zip, tar 계열만 가능)".into());
    }
    if list(archive).map(|i| i.entries.iter().any(|e| e.encrypted)).unwrap_or(false) {
        return Err("암호가 걸린 압축은 추가/삭제를 지원하지 않습니다. 풀어서 다시 압축하세요".into());
    }
    let tmpdir = std::env::temp_dir().join(format!("bufflozip-repack-{}", uniq()));
    std::fs::create_dir_all(&tmpdir).map_err(err)?;
    let result = (|| -> ZResult<()> {
        extract(archive, None, &tmpdir)?;
        // 삭제
        for name in delete {
            if let Some(rel) = safe_rel(name) {
                let p = tmpdir.join(rel);
                if symlink_target_of(&p).is_some() {
                    let _ = std::fs::remove_file(&p);
                } else if p.is_dir() {
                    let _ = std::fs::remove_dir_all(&p);
                } else {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
        // 추가 (덮어쓰기)
        for input in add {
            copy_into(input, &tmpdir)?;
        }
        // tmpdir 안 전체를 다시 압축. 최상위 항목들을 입력으로.
        let mut tops: Vec<PathBuf> = Vec::new();
        for e in std::fs::read_dir(&tmpdir).map_err(err)? {
            tops.push(e.map_err(err)?.path());
        }
        tops.sort();
        if tops.is_empty() {
            // 전부 지워졌으면 빈 압축으로
            return create_empty(archive, format);
        }
        create(archive, &tops)?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&tmpdir);
    result?;
    list(archive)
}

fn create_empty(archive: &Path, format: Format) -> ZResult<()> {
    let tmp = tmp_sibling(archive);
    match format {
        Format::Zip => {
            let file = File::create(&tmp).map_err(err)?;
            zip::ZipWriter::new(file).finish().map_err(err)?;
        }
        f => {
            let file = File::create(&tmp).map_err(err)?;
            let mut builder = tar::Builder::new(tar_writer(f, file)?);
            builder.finish().map_err(err)?;
            let mut writer = builder.into_inner().map_err(err)?;
            writer.flush().map_err(err)?;
            drop(writer);
        }
    }
    std::fs::rename(&tmp, archive).map_err(err)?;
    Ok(())
}

fn copy_into(input: &Path, dest_dir: &Path) -> ZResult<()> {
    let base = input
        .file_name()
        .ok_or_else(|| format!("이름을 알 수 없습니다: {}", input.display()))?;
    let target = dest_dir.join(base);
    if let Some(link) = symlink_target_of(input) {
        return create_symlink_at(&target, &link).map_err(err);
    }
    if input.is_dir() {
        for e in walkdir::WalkDir::new(input) {
            let e = e.map_err(err)?;
            let rel = e.path().strip_prefix(input).map_err(err)?;
            let out = target.join(rel);
            if e.file_type().is_dir() {
                std::fs::create_dir_all(&out).map_err(err)?;
            } else if e.file_type().is_symlink() {
                if let Some(link) = symlink_target_of(e.path()) {
                    create_symlink_at(&out, &link).map_err(err)?;
                }
            } else if e.file_type().is_file() {
                if let Some(p) = out.parent() {
                    std::fs::create_dir_all(p).map_err(err)?;
                }
                std::fs::copy(e.path(), &out).map_err(err)?;
            }
        }
    } else {
        std::fs::copy(input, &target).map_err(err)?;
    }
    Ok(())
}

// ---------- 테스트 ----------

pub fn test_archive(path: &Path) -> ZResult<String> {
    test_archive_with_password(path, "")
}

pub fn test_archive_with_password(path: &Path, password: &str) -> ZResult<String> {
    let normalized = first_part_path(path);
    let path = normalized.as_path();
    let format = detect(path)?;
    if format == Format::Zip && split_part(path).is_some() {
        return Err("분할 zip은 검사할 수 없습니다. 조각을 합친 뒤 검사하세요".into());
    }
    let mut count = 0usize;
    let mut bytes = 0u64;
    match format {
        Format::Zip => {
            let file = File::open(path).map_err(err)?;
            let mut ar = zip::ZipArchive::new(file).map_err(err)?;
            for i in 0..ar.len() {
                let raw = ar.by_index_raw(i).map_err(err)?;
                if raw.encrypted() && password.is_empty() {
                    return Err("암호가 걸린 zip입니다. 암호를 입력하고 검사하세요".into());
                }
                if raw.is_dir() {
                    continue;
                }
                let name = raw.name().to_string();
                drop(raw);
                let mut f = if password.is_empty() {
                    ar.by_index(i).map_err(|e| format!("{name}: {e}"))?
                } else {
                    ar.by_index_decrypt(i, password.as_bytes())
                        .map_err(|_| "암호가 틀렸어요".to_string())?
                };
                bytes += io::copy(&mut f, &mut io::sink())
                    .map_err(|e| format!("{name}: {e}"))?;
                count += 1;
            }
        }
        f if f.is_tar_family() => {
            let mut ar = tar::Archive::new(tar_reader(path, f)?);
            for e in ar.entries().map_err(err)? {
                let mut e = e.map_err(err)?;
                let et = e.header().entry_type();
                if et.is_file() || et.is_gnu_sparse() {
                    bytes += io::copy(&mut e, &mut io::sink()).map_err(err)?;
                    count += 1;
                } else if et.is_symlink() {
                    bytes += e.link_name().map_err(err)?
                        .map(|t| t.to_string_lossy().len() as u64).unwrap_or(0);
                    count += 1;
                }
            }
        }
        f if f.is_single() => {
            let mut dec = single_decoder(path, f)?;
            bytes = io::copy(&mut dec, &mut io::sink()).map_err(err)?;
            count = 1;
        }
        f if f.is_external() => {
            let (c, b) = test_external(path, password)?;
            count = c;
            bytes = b;
        }
        _ => unreachable!(),
    }
    Ok(format!("정상: 파일 {count}개, {bytes}바이트 확인"))
}

// ---------- 7z/rar 등 (시스템 도구) ----------

fn external_tools() -> Vec<&'static str> {
    ["7z", "7zz", "bsdtar"].into_iter().filter(|tool| {
        std::process::Command::new(tool)
            .arg("--help")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok()
    }).collect()
}

fn tool_arg_path(path: &Path) -> String {
    // -로 시작하는 파일명이 옵션으로 읽히지 않게 한다.
    let s = path.to_string_lossy().into_owned();
    if s.starts_with('-') { format!("./{s}") } else { s }
}

fn external_error(tool: &str, stdout: &[u8], stderr: &[u8]) -> String {
    let text = format!("{}\n{}",
        String::from_utf8_lossy(stdout), String::from_utf8_lossy(stderr));
    let lower = text.to_lowercase();
    if lower.contains("break signaled") || lower.contains("enter password")
        || lower.contains("wrong password") || lower.contains("password is incorrect")
        || lower.contains("header is encrypted") || lower.contains("encrypted") && lower.contains("password") {
        return "암호가 필요하거나 암호가 틀렸어요. 암호를 입력하고 다시 시도하세요".into();
    }
    let detail: Vec<&str> = text.lines().map(|l| l.trim())
        .filter(|l| !l.is_empty()
            && !l.starts_with("7-Zip") && !l.starts_with("Scanning")
            && !l.starts_with("Listing archive") && !l.starts_with("Extracting archive")
            && !l.starts_with("Testing archive") && !l.starts_with("--")
            && !l.starts_with("Path =") && !l.starts_with("Type =")
            && !l.starts_with("Physical Size"))
        .collect();
    if detail.is_empty() {
        format!("{tool} 실행에 실패했어요")
    } else {
        format!("{tool}: {}", detail.join(" / "))
    }
}

fn list_external(path: &Path, password: &str) -> ZResult<Vec<Entry>> {
    let tools = external_tools();
    if tools.is_empty() {
        return Err("이 형식을 열려면 p7zip(7z) 또는 bsdtar가 필요합니다. 설치 후 다시 시도하세요".into());
    }
    let mut last_err = String::new();
    for tool in tools {
        match list_external_with(tool, path, password) {
            Ok(entries) => return Ok(entries),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

fn list_external_with(tool: &str, path: &Path, password: &str) -> ZResult<Vec<Entry>> {
    let mut out = Vec::new();
    if tool == "bsdtar" {
        let mut cmd = std::process::Command::new(tool);
        if !password.is_empty() {
            cmd.arg("--passphrase").arg(password);
        }
        let res = cmd.args(["-tvf"]).arg(tool_arg_path(path)).arg("--")
            .stdin(std::process::Stdio::null())
            .output().map_err(err)?;
        if !res.status.success() {
            return Err(external_error(tool, &res.stdout, &res.stderr));
        }
        for line in String::from_utf8_lossy(&res.stdout).lines() {
            // -rw-r--r--  0 user group  size Mon DD YYYY name
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 9 {
                continue;
            }
            let mut name = parts[8..].join(" ");
            // 심볼릭 링크 표기 "name -> target"은 이름만 남긴다.
            if let Some(i) = name.find(" -> ") {
                name.truncate(i);
            }
            let is_dir = line.starts_with('d') || name.ends_with('/');
            if is_dir && !name.ends_with('/') {
                name.push('/');
            }
            out.push(Entry {
                name,
                size: parts[4].parse().unwrap_or(0),
                compressed: 0,
                modified: 0,
                is_dir,
                method: "7Z/RAR".into(),
                encrypted: false,
            });
        }
    } else {
        let mut cmd = std::process::Command::new(tool);
        cmd.args(["l", "-slt"]);
        if !password.is_empty() {
            cmd.arg(format!("-p{password}"));
        }
        let res = cmd.arg("--").arg(path)
            .stdin(std::process::Stdio::null())
            .output().map_err(err)?;
        if !res.status.success() {
            return Err(external_error(tool, &res.stdout, &res.stderr));
        }
        let text = String::from_utf8_lossy(&res.stdout);
        let mut cur: Option<Entry> = None;
        let mut seen_sep = false;
        for line in text.lines() {
            if line.starts_with("----------") {
                seen_sep = true;
                continue;
            }
            if !seen_sep {
                continue;
            }
            if let Some((k, v)) = line.split_once(" = ") {
                let v = v.trim();
                match k.trim() {
                    "Path" => {
                        if let Some(e) = cur.take() {
                            out.push(e);
                        }
                        cur = Some(Entry {
                            name: v.to_string(),
                            size: 0,
                            compressed: 0,
                            modified: 0,
                            is_dir: false,
                            method: "7Z/RAR".into(),
                            encrypted: false,
                        });
                    }
                    "Size" => {
                        if let Some(e) = &mut cur { e.size = v.parse().unwrap_or(0); }
                    }
                    "Packed Size" => {
                        if let Some(e) = &mut cur { e.compressed = v.parse().unwrap_or(0); }
                    }
                    "Folder" => {
                        if let Some(e) = &mut cur {
                            e.is_dir = v == "+";
                            if e.is_dir && !e.name.ends_with('/') {
                                e.name.push('/');
                            }
                        }
                    }
                    "Attributes" => {
                        // 7z 형식은 Folder 대신 "Attributes = D drwxr-xr-x"로 온다.
                        if let Some(e) = &mut cur {
                            if v.starts_with('D') || v.contains(" drwx") || v.contains(" dr-x") {
                                e.is_dir = true;
                                if !e.name.ends_with('/') {
                                    e.name.push('/');
                                }
                            }
                        }
                    }
                    "Encrypted" => {
                        if let Some(e) = &mut cur { e.encrypted = v == "+"; }
                    }
                    "Modified" => {
                        if let Some(e) = &mut cur { e.modified = parse_7z_time(v); }
                    }
                    _ => {}
                }
            }
        }
        if let Some(e) = cur.take() {
            out.push(e);
        }
    }
    Ok(out)
}

/// "2026-12-28 04:30:44.123" -> unix seconds (UTC로 간주)
fn parse_7z_time(v: &str) -> i64 {
    let mut it = v.split(|c| c == '-' || c == ' ' || c == ':');
    let (Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(sec)) =
        (it.next(), it.next(), it.next(), it.next(), it.next(), it.next()) else {
        return 0;
    };
    let (Ok(y), Ok(mo), Ok(d), Ok(h), Ok(mi)) =
        (y.parse::<i64>(), mo.parse::<u32>(), d.parse::<u32>(), h.parse::<i64>(), mi.parse::<i64>()) else {
        return 0;
    };
    let sec: i64 = sec.split('.').next().and_then(|x| x.parse().ok()).unwrap_or(0);
    days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + sec
}

/// src 내용을 dest로 옮기며 묻지 않고 덮어쓴다. 심볼릭 링크는 따라가지
/// 않고 건너뛴다 (zip/tar 풀기와 같은 정책). (파일 수, 바이트) 반환.
fn move_merge(src: &Path, dest: &Path, dest_root: &Path) -> ZResult<(usize, u64)> {
    let md = std::fs::symlink_metadata(src).map_err(err)?;
    if md.file_type().is_symlink() {
        // 외부 도구가 만든 링크 중 대상 폴더 안으로만 풀리는 상대
        // 링크만 옮긴다 (절대/밖으로 나가는 링크는 버림).
        let target = std::fs::read_link(src).map_err(err)?;
        let _ = std::fs::remove_file(src);
        if symlink_target_safe(dest_root, dest, &target) {
            ensure_safe_parent(dest_root, dest).map_err(err)?;
            create_symlink_at(dest, &target).map_err(err)?;
            return Ok((1, target.to_string_lossy().len() as u64));
        }
        return Ok((0, 0));
    }
    if md.is_dir() {
        std::fs::create_dir_all(dest).map_err(err)?;
        let mut files = 0usize;
        let mut bytes = 0u64;
        for e in std::fs::read_dir(src).map_err(err)? {
            let e = e.map_err(err)?;
            let (f, b) = move_merge(&e.path(), &dest.join(e.file_name()), dest_root)?;
            files += f;
            bytes += b;
        }
        let _ = std::fs::remove_dir(src);
        Ok((files, bytes))
    } else {
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(err)?;
        }
        if let Ok(dmd) = std::fs::symlink_metadata(dest) {
            if dmd.is_dir() && !dmd.file_type().is_symlink() {
                return Err(format!("같은 이름의 폴더가 있어 파일로 덮을 수 없어요: {}", dest.display()));
            }
        }
        let size = md.len();
        if std::fs::rename(src, dest).is_err() {
            std::fs::copy(src, dest).map_err(err)?;
            let _ = std::fs::remove_file(src);
        }
        Ok((1, size))
    }
}

fn extract_external(
    path: &Path,
    filter: &Option<HashSet<String>>,
    dest: &Path,
    strip: &Option<String>,
    password: &str,
) -> ZResult<(usize, u64)> {
    let tools = external_tools();
    if tools.is_empty() {
        return Err("이 형식을 풀려면 p7zip(7z) 또는 bsdtar가 필요합니다. 설치 후 다시 시도하세요".into());
    }
    let selected: Vec<String> = match filter {
        None => Vec::new(),
        Some(set) => set.iter().cloned().collect(),
    };
    // 임시 폴더에 먼저 풀고 성공했을 때만 dest로 합친다. 한 도구가 실패하면
    // (예: 7z가 못 푸는 RAR5) 다른 도구로 다시 시도할 수 있고,
    // 반쯤 풀린 파일이 dest에 남지 않는다.
    let mut last_err = String::new();
    for tool in tools {
        let tmp = dest.join(format!(".omazip-ext-{}", uniq()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).map_err(err)?;
        let result = extract_external_with(tool, path, &selected, &tmp, password)
            .and_then(|()| {
                let inner = match strip {
                    Some(prefix) => {
                        let p = tmp.join(prefix.trim_end_matches('/'));
                        if p.is_dir() { p } else { tmp.clone() }
                    }
                    None => tmp.clone(),
                };
                move_merge(&inner, dest, dest)
            });
        let _ = std::fs::remove_dir_all(&tmp);
        match result {
            Ok(r) => return Ok(r),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

fn extract_external_with(
    tool: &str,
    path: &Path,
    selected: &[String],
    dest: &Path,
    password: &str,
) -> ZResult<()> {
    let res = if tool == "bsdtar" {
        let mut cmd = std::process::Command::new(tool);
        if !password.is_empty() {
            cmd.arg("--passphrase").arg(password);
        }
        cmd.arg("-xf").arg(tool_arg_path(path)).arg("-C").arg(dest).arg("--");
        for s in selected {
            cmd.arg(s.trim_end_matches('/'));
        }
        cmd.stdin(std::process::Stdio::null()).output().map_err(err)?
    } else {
        let mut cmd = std::process::Command::new(tool);
        cmd.args(["x", "-y", "-aoa"]);
        if !password.is_empty() {
            cmd.arg(format!("-p{password}"));
        }
        cmd.arg(format!("-o{}", dest.display())).arg("--").arg(path);
        for s in selected {
            cmd.arg(s.trim_end_matches('/'));
        }
        cmd.stdin(std::process::Stdio::null()).output().map_err(err)?
    };
    if res.status.success() {
        Ok(())
    } else {
        Err(external_error(tool, &res.stdout, &res.stderr))
    }
}

fn test_external(path: &Path, password: &str) -> ZResult<(usize, u64)> {
    let tools = external_tools();
    if tools.is_empty() {
        return Err("이 형식을 검사하려면 p7zip(7z) 또는 bsdtar가 필요합니다. 설치 후 다시 시도하세요".into());
    }
    let mut last_err = String::new();
    for tool in tools {
        let res = if tool == "bsdtar" {
            // -xOf는 RAR 폴더 항목에서 실패하므로 임시 폴더에 풀어 검사한다.
            let tmp = std::env::temp_dir().join(format!("omazip-test-{}", uniq()));
            let _ = std::fs::create_dir_all(&tmp);
            let r = extract_external_with(tool, path, &[], &tmp, password);
            let _ = std::fs::remove_dir_all(&tmp);
            match r {
                Ok(_) => {
                    let entries = list_external_with(tool, path, password).unwrap_or_default();
                    return Ok((
                        entries.iter().filter(|e| !e.is_dir).count(),
                        entries.iter().map(|e| e.size).sum(),
                    ));
                }
                Err(e) => { last_err = e; continue; }
            }
        } else {
            let mut cmd = std::process::Command::new(tool);
            cmd.arg("t");
            if !password.is_empty() {
                cmd.arg(format!("-p{password}"));
            }
            cmd.arg("--").arg(path)
                .stdin(std::process::Stdio::null())
                .output()
        };
        match res {
            Ok(res) if res.status.success() => {
                let entries = list_external_with(tool, path, password).unwrap_or_default();
                return Ok((
                    entries.iter().filter(|e| !e.is_dir).count(),
                    entries.iter().map(|e| e.size).sum(),
                ));
            }
            Ok(res) => last_err = external_error(tool, &res.stdout, &res.stderr),
            Err(e) => last_err = err(e),
        }
    }
    Err(last_err)
}

/// 파일이 압축 파일인지 확장자로 판단 (드래그앤드롭 분기용)
pub fn is_archive_name(name: &str) -> bool {
    detect(Path::new(name)).is_ok()
}

// Seek를 쓰는 zip 쓰기 경로에서 경고 방지용 (ZipWriter finish 등)
#[allow(dead_code)]
fn _seek_marker<T: Seek>(_: &T) {}

// ---------- v35: 속도·보안·추가 기능 ----------
use std::sync::OnceLock;
fn list_cache() -> &'static Mutex<HashMap<String, (i128, u64, ArchiveInfo)>> {
    static C: OnceLock<Mutex<HashMap<String, (i128, u64, ArchiveInfo)>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}
fn cache_key(path: &Path) -> (String, i128, u64) {
    let m = std::fs::metadata(path).ok();
    (path.to_string_lossy().into_owned(),
     m.as_ref().and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i128).unwrap_or(0),
     m.map(|m| m.len()).unwrap_or(0))
}
fn list_cache_get(path: &Path) -> Option<ArchiveInfo> {
    let (k, mt, sz) = cache_key(path);
    let guard = list_cache().lock().ok()?;
    guard.get(&k).filter(|(a, b, _)| *a == mt && *b == sz).map(|(_, _, v)| v.clone())
}
fn list_cache_put(path: &Path, info: &ArchiveInfo) {
    let (k, mt, sz) = cache_key(path);
    if let Ok(mut guard) = list_cache().lock() {
        if guard.len() > 32 { guard.clear(); }
        guard.insert(k, (mt, sz, info.clone()));
    }
}
pub fn invalidate_list_cache(path: &Path) {
    if let Ok(mut g) = list_cache().lock() { g.remove(&path.to_string_lossy().into_owned()); }
}
static THREAD_OVERRIDE: AtomicUsize = AtomicUsize::new(0);
pub fn set_thread_override(n: usize) { THREAD_OVERRIDE.store(n.min(16), Ordering::SeqCst); }
pub fn effective_threads() -> usize {
    let o = THREAD_OVERRIDE.load(Ordering::SeqCst);
    if o > 0 { o } else { thread_count() }
}
/// SSD/HDD·네트워크 폴더 감지해 동시 작업 수 조정 (간단 휴리스틱)
pub fn tuned_threads(path: &Path) -> usize {
    let s = path.to_string_lossy();
    if s.starts_with("/mnt/") || s.starts_with("/media/") || s.contains("nfs") {
        effective_threads().min(4)
    } else { effective_threads() }
}
#[derive(Debug, Clone, Serialize)]
pub struct BombReport { pub level: String, pub ratio: f64, pub entries: usize, pub total_size: u64, pub warnings: Vec<String> }
pub fn bomb_report(info: &ArchiveInfo, archive_bytes: u64) -> BombReport {
    let ratio = if archive_bytes > 0 { info.total_size as f64 / archive_bytes as f64 } else { 0.0 };
    let mut warnings = Vec::new();
    if ratio > 100.0 { warnings.push(format!("압축률 {:.0}배", ratio)); }
    if info.entries.len() > 100_000 { warnings.push(format!("항목 {}개", info.entries.len())); }
    if info.total_size > 10 * 1024 * 1024 * 1024 { warnings.push(format!("풀린 크기 {}GB", info.total_size / 1024 / 1024 / 1024)); }
    let level = if (ratio > 1000.0 && info.total_size > 1024 * 1024 * 1024) || info.entries.len() > 1_000_000 || info.total_size > 100 * 1024 * 1024 * 1024 {
        "위험"
    } else if !warnings.is_empty() { "주의" } else { "정상" };
    BombReport { level: level.into(), ratio, entries: info.entries.len(), total_size: info.total_size, warnings }
}
pub fn glob_match(pattern: &str, text: &str) -> bool {
    // * ? glob (재귀 없이 DP)
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let mut dp = vec![vec![false; t.len() + 1]; p.len() + 1];
    dp[0][0] = true;
    for i in 1..=p.len() { if p[i - 1] == '*' { dp[i][0] = dp[i - 1][0]; } }
    for i in 1..=p.len() {
        for j in 1..=t.len() {
            dp[i][j] = match p[i - 1] {
                '*' => dp[i - 1][j] || dp[i][j - 1],
                '?' => dp[i - 1][j - 1],
                c => dp[i - 1][j - 1] && c == t[j - 1],
            };
        }
    }
    dp[p.len()][t.len()]
}
/// 압축률 샘플링: 앞 64KiB를 zstd로 눌러 보고 거의 안 줄면 저장만 판단
pub fn sample_should_store(path: &Path) -> bool {
    if is_already_compressed(&path.to_string_lossy()) { return true; }
    let Ok(mut f) = File::open(path) else { return false };
    let mut buf = vec![0u8; 64 * 1024];
    let Ok(n) = f.read(&mut buf) else { return false };
    if n < 4096 { return false; }
    match zstd::bulk::compress(&buf[..n], 1) {
        Ok(c) => c.len() as f64 > n as f64 * 0.95,
        Err(_) => false,
    }
}
fn create_each_folder(dest: &Path, inputs: &[PathBuf], job: &Job, options: &CreateOptions) -> ZResult<ExtractResult> {
    let parent = dest.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."));
    let ext = dest.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let suffix = if ext.contains(".tar.") { format!(".tar.{}", ext.rsplit('.').next().unwrap_or("zst")) }
        else { format!(".{}", ext.rsplit('.').next().unwrap_or("zip")) };
    let mut total_files = 0usize; let mut total_bytes = 0u64; let mut last = String::new();
    let mut opts = options.clone(); opts.each_folder = false;
    for input in inputs {
        let stem = input.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "archive".into());
        let out = parent.join(format!("{stem}{suffix}"));
        let r = create_with_options(&out, std::slice::from_ref(input), job.clone(), opts.clone())?;
        total_files += r.files; total_bytes += r.bytes; last = r.dest;
    }
    Ok(ExtractResult { files: total_files, bytes: total_bytes, dest: last, threads: effective_threads(), stripped: String::new() })
}
fn create_zip_aes(dest: &Path, inputs: &[PathBuf], job: &Job, password: &str, ctx: &ExpandCtx) -> ZResult<(usize, u64)> {
    let items = expand_inputs(inputs, ctx)?;
    let file = File::create(dest).map_err(err)?;
    let mut zw = zip::ZipWriter::new(file);
    let mut files = 0usize; let mut bytes = 0u64;
    for (disk, arc, is_dir) in &items {
        if *is_dir {
            zw.add_directory(arc, zip_file_options(disk)).map_err(err)?;
        } else if let Some(target) = symlink_target_of(disk) {
            let opts = zip_file_options(disk).with_aes_encryption(zip::AesMode::Aes256, password);
            let target_s = target.to_string_lossy().into_owned();
            zw.add_symlink(arc, &target_s, opts).map_err(err)?;
            bytes += target_s.len() as u64;
            if let Some(j) = job { j.add_bytes(target_s.len() as u64); }
            if let Some(j) = job { j.file_done(); }
            files += 1;
        } else {
            let opts = zip_file_options(disk).with_aes_encryption(zip::AesMode::Aes256, password);
            zw.start_file(arc, opts).map_err(err)?;
            let mut f = File::open(disk).map_err(err)?;
            bytes += copy_stream_job(&mut f, &mut zw, job, arc).map_err(err)?;
            if let Some(j) = job { j.file_done(); }
            files += 1;
        }
    }
    zw.finish().map_err(err)?;
    Ok((files, bytes))
}
/// 암호 zip 풀기 (AES-256)
pub fn extract_zip_password(path: &Path, dest: &Path, password: &str) -> ZResult<ExtractResult> {
    std::fs::create_dir_all(dest).map_err(err)?;
    let (files, bytes) = extract_zip_password_inner(path, &None, dest, &None, password)?;
    Ok(ExtractResult { files, bytes, dest: dest.to_string_lossy().into_owned(),
        threads: effective_threads(), stripped: String::new() })
}

fn extract_zip_password_inner(
    path: &Path,
    filter: &Option<HashSet<String>>,
    dest: &Path,
    strip: &Option<String>,
    password: &str,
) -> ZResult<(usize, u64)> {
    let file = File::open(path).map_err(err)?;
    let mut ar = zip::ZipArchive::new(file).map_err(err)?;
    let mut files = 0usize;
    let mut bytes = 0u64;
    let mut seen: HashSet<PathBuf> = HashSet::new();
    // 같은 출력 경로는 마지막 것만 (순차 풀기와 같은 결과)
    let mut last: HashMap<PathBuf, usize> = HashMap::new();
    for i in 0..ar.len() {
        let f = ar.by_index_raw(i).map_err(err)?;
        if f.is_dir() { continue; }
        if let Some(rel) = safe_rel(f.name()).and_then(|r| strip_rel(&r, strip)) {
            last.insert(dest.join(rel), i);
        }
    }
    for i in 0..ar.len() {
        let (name, is_dir, mode, modified) = {
            let f = ar.by_index_raw(i).map_err(err)?;
            (f.name().to_string(), f.is_dir(), f.unix_mode().unwrap_or(0), zip_modified(&f))
        };
        if !wanted(filter, &name) { continue; }
        let Some(rel) = safe_rel(&name) else { continue };
        let Some(rel) = strip_rel(&rel, strip) else { continue };
        let out_path = dest.join(&rel);
        if is_dir {
            ensure_safe_parent(dest, &out_path.join(".keep")).map_err(err)?;
            std::fs::create_dir_all(&out_path).map_err(err)?;
            continue;
        }
        if last.get(&out_path) != Some(&i) || !seen.insert(out_path.clone()) { continue; }
        ensure_safe_parent(dest, &out_path).map_err(err)?;
        let mut f = ar.by_index_decrypt(i, password.as_bytes())
            .map_err(|_| "암호가 틀렸어요".to_string())?;
        if mode & 0o170000 == 0o120000 {
            let mut target = String::new();
            f.by_ref().take(64 * 1024).read_to_string(&mut target)
                .map_err(|e| format!("{name}: {e}"))?;
            let target = PathBuf::from(target.trim_end_matches('\0'));
            if symlink_target_safe(dest, &out_path, &target) {
                create_symlink_at(&out_path, &target)
                    .map_err(|e| format!("{name}: {e}"))?;
                bytes += target.to_string_lossy().len() as u64;
                files += 1;
            }
            continue;
        }
        bytes += write_overwrite(&out_path, &mut f)
            .map_err(|e| format!("{name}: {e}"))?;
        set_mode(&out_path, mode);
        set_mtime(&out_path, modified);
        files += 1;
    }
    Ok((files, bytes))
}

fn create_7z(dest: &Path, inputs: &[PathBuf], options: &CreateOptions, ctx: &ExpandCtx) -> ZResult<ExtractResult> {
    let tool = ["7z", "7zz"].into_iter().find(|t| std::process::Command::new(t).arg("--help")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok())
        .ok_or("7z 만들려면 p7zip(7z)이 필요합니다. 설치 후 다시 시도하세요")?;
    // 임시 파일에 만들고 성공했을 때만 교체한다 (실패해도 옛 파일 유지).
    // dest가 입력 폴더 안에 있으면 옛 dest가 새 압축에 들어가지 않게 치워 둔다.
    let tmp = tmp_sibling(dest);
    let _ = std::fs::remove_file(&tmp);
    let backup = dest.with_file_name(format!(".omazip-backup-{}",
        std::process::id()));
    let had_old = dest.exists();
    if had_old {
        std::fs::rename(dest, &backup).map_err(err)?;
    }
    let result = (|| -> ZResult<()> {
        let mut cmd = std::process::Command::new(tool);
        // -snl: 심볼릭 링크를 대상 내용으로 풀지 말고 링크로 저장
        cmd.args(["a", "-t7z", "-y", "-snl", &format!("-mmt={}", effective_threads())]);
        if !options.password.is_empty() {
            cmd.arg(format!("-p{}", options.password)).arg("-mhe=on");
        }
        for pat in &options.exclude_patterns {
            cmd.arg(format!("-xr!{pat}"));
        }
        cmd.arg("--").arg(&tmp);
        for i in inputs { cmd.arg(i); }
        let out = cmd.stdin(std::process::Stdio::null()).output().map_err(err)?;
        if !out.status.success() {
            return Err(external_error(tool, &out.stdout, &out.stderr));
        }
        let _ = ctx;
        std::fs::rename(&tmp, dest).map_err(err)?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            if had_old { let _ = std::fs::remove_file(&backup); }
            invalidate_list_cache(dest);
            let info = list_with_password(dest, &options.password)
                .unwrap_or(ArchiveInfo { path: dest.to_string_lossy().into_owned(),
                    format: "7Z".into(), entries: vec![], total_size: 0, total_compressed: 0 });
            Ok(ExtractResult {
                files: info.entries.iter().filter(|e| !e.is_dir).count(),
                bytes: info.total_size,
                dest: dest.to_string_lossy().into_owned(),
                threads: effective_threads(), stripped: String::new() })
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            if had_old {
                let _ = std::fs::remove_file(dest);
                let _ = std::fs::rename(&backup, dest);
            }
            Err(e)
        }
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct Conflict { pub name: String, pub existing_size: u64, pub new_size: u64, pub existing_modified: i64, pub new_modified: i64 }
pub fn extract_conflicts(path: &Path, selected: Option<Vec<String>>, dest: &Path) -> ZResult<Vec<Conflict>> {
    let info = list(path)?;
    let strip = smart_strip_prefix(path, &selected);
    let filter: Option<HashSet<String>> = selected.map(|v| v.into_iter().collect());
    let mut out = Vec::new();
    for e in &info.entries {
        if e.is_dir || !wanted(&filter, &e.name) { continue; }
        let Some(rel) = safe_rel(&e.name) else { continue };
        let Some(rel) = strip_rel(&rel, &strip) else { continue };
        let target = dest.join(&rel);
        if target.exists() && !target.is_dir() {
            let m = std::fs::metadata(&target).ok();
            out.push(Conflict { name: rel.to_string_lossy().into_owned(),
                existing_size: m.as_ref().map(|m| m.len()).unwrap_or(0), new_size: e.size,
                existing_modified: m.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0),
                new_modified: e.modified });
        }
    }
    Ok(out)
}
/// 충돌 정책: overwrite / skip / rename / newer / trash(휴지통 백업 후 덮어쓰기)
pub fn extract_with_policy(path: &Path, selected: Option<Vec<String>>, dest: &Path, policy: &str) -> ZResult<ExtractResult> {
    extract_with_policy_password(path, selected, dest, policy, "")
}

pub fn extract_with_policy_password(path: &Path, selected: Option<Vec<String>>, dest: &Path, policy: &str, password: &str) -> ZResult<ExtractResult> {
    if !matches!(policy, "" | "overwrite" | "skip" | "rename" | "newer" | "trash") {
        return Err(format!("알 수 없는 충돌 정책입니다: {policy}"));
    }
    if policy == "overwrite" || policy.is_empty() {
        return extract_with_password(path, selected, dest, password);
    }
    let tmp = std::env::temp_dir().join(format!("omazip-policy-{}", uniq()));
    std::fs::create_dir_all(&tmp).map_err(err)?;
    let result = (|| -> ZResult<ExtractResult> {
        let r = extract_with_password(path, selected, &tmp, password)?;
        let mut files = 0usize; let mut bytes = 0u64;
        let trash_dir = dest.join(".omazip-trash").join(format!("{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)));
        for e in walkdir::WalkDir::new(&tmp) {
            let e = e.map_err(err)?;
            if e.file_type().is_dir() {
                // 빈 폴더도 그대로 만든다.
                if e.path() != tmp.as_path() {
                    let rel = e.path().strip_prefix(&tmp).map_err(err)?;
                    std::fs::create_dir_all(dest.join(rel)).map_err(err)?;
                }
                continue;
            }
            let is_link = e.file_type().is_symlink();
            if !e.file_type().is_file() && !is_link { continue; }
            let rel = e.path().strip_prefix(&tmp).map_err(err)?.to_path_buf();
            let mut target = dest.join(&rel);
            if std::fs::symlink_metadata(&target).is_ok() {
                match policy {
                    "skip" => continue,
                    "newer" => {
                        let old = std::fs::metadata(&target).and_then(|m| m.modified()).ok();
                        let new = e.metadata().ok().and_then(|m| m.modified().ok());
                        if old >= new { continue; }
                    }
                    "rename" => {
                        let stem = target.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                        let ext = target.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
                        let parent = target.parent().map(|p| p.to_path_buf()).unwrap_or_default();
                        let mut n = 1;
                        loop {
                            target = parent.join(format!("{stem} ({n}){ext}"));
                            if std::fs::symlink_metadata(&target).is_err() { break; }
                            n += 1;
                        }
                    }
                    "trash" => {
                        let backup = trash_dir.join(&rel);
                        if let Some(p) = backup.parent() { std::fs::create_dir_all(p).map_err(err)?; }
                        std::fs::rename(&target, &backup).or_else(|_| std::fs::copy(&target, &backup).map(|_| ())).map_err(err)?;
                    }
                    _ => {}
                }
            }
            if let Some(p) = target.parent() { std::fs::create_dir_all(p).map_err(err)?; }
            ensure_safe_parent(dest, &target).map_err(err)?;
            if is_link {
                // tmp 안 링크는 이미 안전 검사를 통과한 것만 있다.
                if let Some(link) = symlink_target_of(e.path()) {
                    create_symlink_at(&target, &link).map_err(err)?;
                    bytes += link.to_string_lossy().len() as u64;
                    files += 1;
                }
                continue;
            }
            if let Ok(md) = std::fs::symlink_metadata(&target) {
                if md.file_type().is_symlink() {
                    let _ = std::fs::remove_file(&target);
                }
            }
            bytes += std::fs::copy(e.path(), &target).map_err(err)?;
            if let Ok(md) = e.metadata() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    set_mode(&target, md.permissions().mode());
                }
                if let Ok(t) = md.modified() {
                    if let Ok(d) = t.duration_since(std::time::UNIX_EPOCH) {
                        set_mtime(&target, d.as_secs() as i64);
                    }
                }
            }
            files += 1;
        }
        Ok(ExtractResult { files, bytes, dest: dest.to_string_lossy().into_owned(), threads: r.threads, stripped: r.stripped })
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result
}
// SHA-256 (순수 구현, 외부 크레이트 없이)
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2];
    let mut h: [u32; 8] = [0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19];
    let bitlen = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend_from_slice(&bitlen.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 { w[i] = u32::from_be_bytes([chunk[i*4], chunk[i*4+1], chunk[i*4+2], chunk[i*4+3]]); }
        for i in 16..64 {
            let s0 = w[i-15].rotate_right(7) ^ w[i-15].rotate_right(18) ^ (w[i-15] >> 3);
            let s1 = w[i-2].rotate_right(17) ^ w[i-2].rotate_right(19) ^ (w[i-2] >> 10);
            w[i] = w[i-16].wrapping_add(s0).wrapping_add(w[i-7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) = (h[0],h[1],h[2],h[3],h[4],h[5],h[6],h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g; g = f; f = e; e = d.wrapping_add(t1); d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        h = [h[0].wrapping_add(a),h[1].wrapping_add(b),h[2].wrapping_add(c),h[3].wrapping_add(d),
             h[4].wrapping_add(e),h[5].wrapping_add(f),h[6].wrapping_add(g),h[7].wrapping_add(hh)];
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}
pub fn crc32_hex(data: &[u8]) -> String {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 { crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 }; }
    }
    format!("{:08x}", !crc)
}
fn read_entry_bytes(path: &Path, name: &str) -> ZResult<Vec<u8>> {
    let tmp = std::env::temp_dir().join(format!("omazip-read-{}", uniq()));
    std::fs::create_dir_all(&tmp).map_err(err)?;
    let result = (|| -> ZResult<Vec<u8>> {
        extract(path, Some(vec![name.to_string()]), &tmp)?;
        let rel = safe_rel(name).ok_or("잘못된 경로")?;
        std::fs::read(tmp.join(rel)).map_err(err)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result
}
struct Sha256 {
    h: [u32; 8],
    buf: Vec<u8>,
    len: u64,
}
impl Sha256 {
    fn new() -> Self {
        Self { h: [0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19],
               buf: Vec::new(), len: 0 }
    }
    fn update(&mut self, mut data: &[u8]) {
        self.len += data.len() as u64;
        if !self.buf.is_empty() {
            let take = (64 - self.buf.len()).min(data.len());
            self.buf.extend_from_slice(&data[..take]);
            data = &data[take..];
            if self.buf.len() == 64 {
                let block = std::mem::take(&mut self.buf);
                self.compress(&block);
            }
        }
        while data.len() >= 64 {
            self.compress(&data[..64]);
            data = &data[64..];
        }
        self.buf.extend_from_slice(data);
    }
    fn compress(&mut self, chunk: &[u8]) {
        const K: [u32; 64] = [0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2];
        let mut w = [0u32; 64];
        for i in 0..16 { w[i] = u32::from_be_bytes([chunk[i*4], chunk[i*4+1], chunk[i*4+2], chunk[i*4+3]]); }
        for i in 16..64 {
            let s0 = w[i-15].rotate_right(7) ^ w[i-15].rotate_right(18) ^ (w[i-15] >> 3);
            let s1 = w[i-2].rotate_right(17) ^ w[i-2].rotate_right(19) ^ (w[i-2] >> 10);
            w[i] = w[i-16].wrapping_add(s0).wrapping_add(w[i-7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (self.h[0],self.h[1],self.h[2],self.h[3],self.h[4],self.h[5],self.h[6],self.h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g; g = f; f = e; e = d.wrapping_add(t1); d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        self.h = [self.h[0].wrapping_add(a),self.h[1].wrapping_add(b),self.h[2].wrapping_add(c),self.h[3].wrapping_add(d),
                  self.h[4].wrapping_add(e),self.h[5].wrapping_add(f),self.h[6].wrapping_add(g),self.h[7].wrapping_add(hh)];
    }
    fn finish(mut self) -> String {
        let bitlen = self.len * 8;
        self.buf.push(0x80);
        while self.buf.len() % 64 != 56 { self.buf.push(0); }
        self.buf.extend_from_slice(&bitlen.to_be_bytes());
        let blocks = std::mem::take(&mut self.buf);
        for chunk in blocks.chunks(64) {
            self.compress(chunk);
        }
        self.h.iter().map(|x| format!("{x:08x}")).collect()
    }
}

fn hash_reader(reader: &mut dyn Read) -> io::Result<(String, String, u64)> {
    let mut sha = Sha256::new();
    let mut crc: u32 = 0xFFFF_FFFF;
    let mut buf = vec![0u8; 256 * 1024];
    let mut size = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 { break; }
        sha.update(&buf[..n]);
        for &b in &buf[..n] {
            crc ^= b as u32;
            for _ in 0..8 { crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 }; }
        }
        size += n as u64;
    }
    Ok((sha.finish(), format!("{:08x}", !crc), size))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChecksumLine { pub name: String, pub sha256: String, pub crc32: String, pub size: u64 }

/// 모든 항목을 한 번씩만 읽어 검사표를 만든다 (항목마다 다시 풀지 않음).
pub fn checksum_manifest(path: &Path) -> ZResult<Vec<ChecksumLine>> {
    let normalized = first_part_path(path);
    let path = normalized.as_path();
    let format = detect(path)?;
    let mut out = Vec::new();
    match format {
        Format::Zip => {
            let file = File::open(path).map_err(err)?;
            let mut ar = zip::ZipArchive::new(file).map_err(err)?;
            for i in 0..ar.len() {
                let (name, is_dir, encrypted) = {
                    let f = ar.by_index_raw(i).map_err(err)?;
                    (f.name().to_string(), f.is_dir(), f.encrypted())
                };
                if is_dir { continue; }
                if encrypted {
                    return Err("암호가 걸린 zip은 검사표를 만들 수 없어요".into());
                }
                let mut f = ar.by_index(i).map_err(|e| format!("{name}: {e}"))?;
                let (sha256, crc32, size) = hash_reader(&mut f)
                    .map_err(|e| format!("{name}: {e}"))?;
                out.push(ChecksumLine { name, sha256, crc32, size });
            }
        }
        f if f.is_tar_family() => {
            let mut ar = tar::Archive::new(tar_reader(path, f)?);
            for e in ar.entries().map_err(err)? {
                let mut e = e.map_err(err)?;
                let et = e.header().entry_type();
                let name = e.path().map_err(err)?.to_string_lossy().into_owned();
                if et.is_symlink() {
                    // zip 쪽과 같이 링크 대상 문자열을 해시한다.
                    let target = e.link_name().map_err(err)?
                        .map(|t| t.to_string_lossy().into_owned()).unwrap_or_default();
                    let (sha256, crc32, size) = hash_reader(&mut io::Cursor::new(target.into_bytes()))
                        .map_err(|e| format!("{name}: {e}"))?;
                    out.push(ChecksumLine { name, sha256, crc32, size });
                    continue;
                }
                if !et.is_file() && !et.is_gnu_sparse() { continue; }
                let (sha256, crc32, size) = hash_reader(&mut e)
                    .map_err(|e| format!("{name}: {e}"))?;
                out.push(ChecksumLine { name, sha256, crc32, size });
            }
        }
        f if f.is_single() => {
            let mut dec = single_decoder(path, f)?;
            let (sha256, crc32, size) = hash_reader(&mut dec).map_err(err)?;
            out.push(ChecksumLine { name: single_inner_name(path), sha256, crc32, size });
        }
        f if f.is_external() => {
            let tmp = std::env::temp_dir().join(format!("omazip-checksum-{}", uniq()));
            std::fs::create_dir_all(&tmp).map_err(err)?;
            let result = (|| -> ZResult<Vec<ChecksumLine>> {
                extract(path, None, &tmp)?;
                let mut lines = Vec::new();
                for e in walkdir::WalkDir::new(&tmp).sort_by_file_name() {
                    let e = e.map_err(err)?;
                    if !e.file_type().is_file() { continue; }
                    let rel = e.path().strip_prefix(&tmp).map_err(err)?
                        .to_string_lossy().replace('\\', "/");
                    let mut file = File::open(e.path()).map_err(err)?;
                    let (sha256, crc32, size) = hash_reader(&mut file).map_err(err)?;
                    lines.push(ChecksumLine { name: rel, sha256, crc32, size });
                }
                Ok(lines)
            })();
            let _ = std::fs::remove_dir_all(&tmp);
            out = result?;
        }
        _ => unreachable!(),
    }
    Ok(out)
}

pub fn verify_manifest(path: &Path, manifest: &[ChecksumLine]) -> ZResult<Vec<String>> {
    let current = checksum_manifest(path)?;
    let by_name: HashMap<&str, &ChecksumLine> =
        current.iter().map(|l| (l.name.as_str(), l)).collect();
    let mut bad = Vec::new();
    for line in manifest {
        match by_name.get(line.name.as_str()) {
            Some(c) if c.sha256 == line.sha256 => {}
            Some(_) => bad.push(format!("{}: SHA-256 불일치", line.name)),
            None => bad.push(format!("{}: 항목이 없습니다", line.name)),
        }
    }
    Ok(bad)
}
#[derive(Debug, Clone, Serialize)]
pub struct Preview { pub kind: String, pub text: String, pub data_url: String }
pub fn preview_entry(path: &Path, name: &str) -> ZResult<Preview> {
    let data = read_entry_bytes(path, name)?;
    let lower = name.to_lowercase();
    if lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".jpeg") || lower.ends_with(".gif") || lower.ends_with(".webp") {
        let mime = if lower.ends_with(".png") { "image/png" } else if lower.ends_with(".gif") { "image/gif" }
            else if lower.ends_with(".webp") { "image/webp" } else { "image/jpeg" };
        if data.len() > 8 * 1024 * 1024 {
            return Ok(Preview { kind: "text".into(),
                text: format!("이미지가 커서 미리보기를 생략했어요 ({:.1}MB)", data.len() as f64 / 1048576.0),
                data_url: String::new() });
        }
        return Ok(Preview { kind: "image".into(), text: String::new(),
            data_url: format!("data:{mime};base64,{}", base64_encode(&data)) });
    }
    if lower.ends_with(".pdf") {
        let text = String::from_utf8_lossy(&data[..data.len().min(200_000)]).into_owned();
        let mut out = String::new();
        let mut rest = text.as_str();
        while let Some(i) = rest.find('(') {
            if let Some(j) = rest[i..].find(')') {
                let seg = &rest[i + 1..i + j];
                if seg.chars().filter(|c| c.is_alphanumeric() || *c == ' ').count() > 2 { out.push_str(seg); out.push(' '); }
                rest = &rest[i + j + 1..];
                if out.len() > 4000 { break; }
            } else { break; }
        }
        return Ok(Preview { kind: "pdf".into(), text: if out.trim().is_empty() { "PDF 첫 페이지 텍스트를 못 읽었어요 (이미지 PDF일 수 있어요)".into() } else { out }, data_url: String::new() });
    }
    Ok(Preview { kind: "text".into(), text: String::from_utf8_lossy(&data[..data.len().min(100_000)]).into_owned(), data_url: String::new() })
}
fn base64_encode(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        out.push(T[(b[0] >> 2) as usize] as char);
        out.push(T[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if c.len() > 1 { T[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char } else { '=' });
        out.push(if c.len() > 2 { T[(b[2] & 63) as usize] as char } else { '=' });
    }
    out
}
pub fn rename_entry(archive: &Path, old: &str, new: &str) -> ZResult<ArchiveInfo> {
    if safe_rel(new).is_none() { return Err("새 이름이 잘못됐어요".into()); }
    if let Ok(info) = list(archive) {
        let new_trim = new.trim_end_matches('/');
        if info.entries.iter().any(|e| e.name.trim_end_matches('/') == new_trim
            && e.name.trim_end_matches('/') != old.trim_end_matches('/')) {
            return Err(format!("이미 있는 이름입니다: {new}"));
        }
        if !info.entries.iter().any(|e| e.name == old
            || e.name.starts_with(&format!("{}/", old.trim_end_matches('/')))) {
            return Err(format!("항목을 찾지 못했어요: {old}"));
        }
    }
    let format = detect(archive)?;
    if format == Format::Zip {
        // raw copy로 재압축 없이 이름만 바꾼다
        let tmp = tmp_sibling(archive);
        let result = (|| -> ZResult<()> {
            let file = File::open(archive).map_err(err)?;
            let mut ar = zip::ZipArchive::new(file).map_err(err)?;
            let out = File::create(&tmp).map_err(err)?;
            let mut zw = zip::ZipWriter::new(out);
            zw.set_comment(String::from_utf8_lossy(ar.comment()).into_owned());
            for i in 0..ar.len() {
                let entry = ar.by_index_raw(i).map_err(err)?;
                if entry.name() == old || entry.name().starts_with(&format!("{}/", old.trim_end_matches('/'))) {
                    let renamed = format!("{}{}", new.trim_end_matches('/'), &entry.name()[old.trim_end_matches('/').len()..]);
                    zw.raw_copy_file_rename(entry, renamed).map_err(err)?;
                } else {
                    zw.raw_copy_file(entry).map_err(err)?;
                }
            }
            zw.finish().map_err(err)?;
            Ok(())
        })();
        match result {
            Ok(()) => { std::fs::rename(&tmp, archive).map_err(err)?; }
            Err(e) => { let _ = std::fs::remove_file(&tmp); return Err(e); }
        }
        invalidate_list_cache(archive);
        return list(archive);
    }
    // tar 계열: 임시 폴더에서 이름 바꾸고 다시 포장
    let tmp = std::env::temp_dir().join(format!("omazip-rename-{}", uniq()));
    std::fs::create_dir_all(&tmp).map_err(err)?;
    let result = (|| -> ZResult<ArchiveInfo> {
        extract(archive, None, &tmp)?;
        let from = tmp.join(safe_rel(old).ok_or("잘못된 경로")?);
        let to = tmp.join(safe_rel(new).ok_or("잘못된 경로")?);
        if let Some(p) = to.parent() { std::fs::create_dir_all(p).map_err(err)?; }
        std::fs::rename(&from, &to).map_err(err)?;
        let mut tops: Vec<PathBuf> = std::fs::read_dir(&tmp).map_err(err)?.map(|e| e.map(|e| e.path())).collect::<Result<_, _>>().map_err(err)?;
        tops.sort();
        create(archive, &tops)?;
        invalidate_list_cache(archive);
        list(archive)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result
}
pub fn zip_comment(archive: &Path) -> ZResult<String> {
    let file = File::open(archive).map_err(err)?;
    let ar = zip::ZipArchive::new(file).map_err(err)?;
    Ok(String::from_utf8_lossy(ar.comment()).into_owned())
}
pub fn set_zip_comment(archive: &Path, comment: &str) -> ZResult<ArchiveInfo> {
    let tmp = tmp_sibling(archive);
    let result = (|| -> ZResult<()> {
        let file = File::open(archive).map_err(err)?;
        let mut ar = zip::ZipArchive::new(file).map_err(err)?;
        let out = File::create(&tmp).map_err(err)?;
        let mut zw = zip::ZipWriter::new(out);
        zw.set_comment(comment);
        for i in 0..ar.len() {
            let entry = ar.by_index_raw(i).map_err(err)?;
            zw.raw_copy_file(entry).map_err(err)?;
        }
        zw.finish().map_err(err)?;
        Ok(())
    })();
    match result {
        Ok(()) => { std::fs::rename(&tmp, archive).map_err(err)?; }
        Err(e) => { let _ = std::fs::remove_file(&tmp); return Err(e); }
    }
    invalidate_list_cache(archive);
    list(archive)
}
pub fn convert_format(src: &Path, dest: &Path, options: CreateOptions) -> ZResult<ExtractResult> {
    let tmp = std::env::temp_dir().join(format!("omazip-convert-{}", uniq()));
    std::fs::create_dir_all(&tmp).map_err(err)?;
    let result = (|| -> ZResult<ExtractResult> {
        extract(src, None, &tmp)?;
        let mut tops: Vec<PathBuf> = std::fs::read_dir(&tmp).map_err(err)?.map(|e| e.map(|e| e.path())).collect::<Result<_, _>>().map_err(err)?;
        tops.sort();
        if tops.is_empty() { return Err("변환할 내용이 없습니다".into()); }
        create_with_options(dest, &tops, None, options)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result
}
pub fn missing_parts(path: &Path) -> Vec<String> {
    let Some((base, _)) = split_part(path) else { return Vec::new() };
    let mut missing = Vec::new();
    let mut last = 0usize;
    for i in 1..=999 {
        if split_part_path(&base, i).exists() { last = i; }
    }
    for i in 1..=last {
        let p = split_part_path(&base, i);
        if !p.exists() { missing.push(p.to_string_lossy().into_owned()); }
    }
    missing
}
pub fn join_parts(first: &Path, dest: &Path) -> ZResult<ExtractResult> {
    let missing = missing_parts(first);
    if !missing.is_empty() { return Err(format!("누락된 분할 조각: {}", missing.join(", "))); }
    // dest가 분할 조각 자신이면 읽으면서 지워 버리므로 막는다.
    if let Some((base, _)) = split_part(first) {
        let dest_abs = dest.canonicalize().ok()
            .or_else(|| dest.parent().and_then(|p| p.canonicalize().ok())
                .map(|p| p.join(dest.file_name().unwrap_or_default())));
        for i in 1..=999 {
            let part = split_part_path(&base, i);
            if let (Some(d), Ok(c)) = (&dest_abs, part.canonicalize()) {
                if *d == c {
                    return Err("합친 결과를 분할 조각 파일에 덮어쓸 수 없어요. 다른 이름을 고르세요".into());
                }
            }
        }
    }
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(err)?;
        }
    }
    let tmp = tmp_sibling(dest);
    let result = (|| -> ZResult<u64> {
        let mut reader = open_reader(first)?;
        let mut out = File::create(&tmp).map_err(err)?;
        let bytes = io::copy(&mut reader, &mut out).map_err(err)?;
        out.flush().map_err(err)?;
        drop(out);
        std::fs::rename(&tmp, dest).map_err(err)?;
        Ok(bytes)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    let bytes = result?;
    invalidate_list_cache(dest);
    Ok(ExtractResult { files: 1, bytes, dest: dest.to_string_lossy().into_owned(), threads: 1, stripped: String::new() })
}

pub fn split_file(src: &Path, part_bytes: u64) -> ZResult<Vec<String>> {
    if part_bytes == 0 { return Err("조각 크기가 0입니다".into()); }
    let mut input = File::open(src).map_err(err)?;
    // 이전 분할의 옛 조각이 남으면 합칠 때 섞이므로 먼저 지운다.
    for i in 1..=999 {
        let old = split_part_path(src, i);
        if old.exists() { let _ = std::fs::remove_file(&old); }
    }
    let mut parts = Vec::new();
    let mut index = 1usize;
    loop {
        let part = split_part_path(src, index);
        let mut out = File::create(&part).map_err(err)?;
        let n = io::copy(&mut Read::by_ref(&mut input).take(part_bytes), &mut out).map_err(err)?;
        if n == 0 { let _ = std::fs::remove_file(&part); break; }
        parts.push(part.to_string_lossy().into_owned());
        index += 1;
        if n < part_bytes { break; }
    }
    Ok(parts)
}

/// 손상된 zip 복구 시도: 로컬 헤더를 스캔해 읽을 수 있는 항목만 새 zip으로.
/// 깨진 헤더는 건너뛰고 다음 헤더를 다시 찾으며, CRC가 맞는 항목만 살린다.
pub fn repair_zip(src: &Path, dest: &Path) -> ZResult<ExtractResult> {
    if src.canonicalize().ok() == dest.canonicalize().ok() && src.exists() {
        return Err("복구 결과를 원본 파일에 덮어쓸 수 없어요. 다른 이름을 고르세요".into());
    }
    let data = std::fs::read(src).map_err(err)?;
    let tmp = tmp_sibling(dest);
    let result = repair_zip_inner(&data, &tmp);
    match result {
        Ok((files, bytes)) => {
            if let Some(parent) = dest.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent).map_err(err)?;
                }
            }
            std::fs::rename(&tmp, dest).map_err(err)?;
            invalidate_list_cache(dest);
            Ok(ExtractResult { files, bytes, dest: dest.to_string_lossy().into_owned(),
                threads: 1, stripped: String::new() })
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

fn repair_zip_inner(data: &[u8], tmp: &Path) -> ZResult<(usize, u64)> {
    let out = File::create(tmp).map_err(err)?;
    let mut zw = zip::ZipWriter::new(out);
    let mut files = 0usize;
    let mut bytes = 0u64;
    let mut pos = 0usize;
    let mut encrypted_seen = false;
    let mut seen: HashSet<String> = HashSet::new();
    while pos + 30 <= data.len() {
        if &data[pos..pos + 4] != b"PK\x03\x04" { pos += 1; continue; }
        let flags = u16::from_le_bytes([data[pos + 6], data[pos + 7]]);
        let method = u16::from_le_bytes([data[pos + 8], data[pos + 9]]);
        let crc = u32::from_le_bytes([data[pos + 14], data[pos + 15], data[pos + 16], data[pos + 17]]);
        let comp_size = u32::from_le_bytes([data[pos + 18], data[pos + 19], data[pos + 20], data[pos + 21]]) as usize;
        let name_len = u16::from_le_bytes([data[pos + 26], data[pos + 27]]) as usize;
        let extra_len = u16::from_le_bytes([data[pos + 28], data[pos + 29]]) as usize;
        let name_start = pos + 30;
        // 깨진 헤더면 여기서 멈추지 않고 다음 바이트부터 다시 찾는다.
        if name_len == 0 || name_len > 4096 || extra_len > 65535
            || name_start + name_len + extra_len > data.len() {
            pos += 1;
            continue;
        }
        let name = String::from_utf8_lossy(&data[name_start..name_start + name_len]).into_owned();
        let data_start = name_start + name_len + extra_len;
        if method == 99 || flags & 0x1 != 0 {
            encrypted_seen = true;
        }
        if safe_rel(&name).is_none() || name.ends_with('/') {
            pos = if comp_size > 0 && comp_size != 0xFFFF_FFFF {
                (data_start + comp_size).min(data.len())
            } else { data_start };
            continue;
        }
        let has_descriptor = flags & 0x8 != 0;
        let (content, next_pos): (Option<Vec<u8>>, usize) =
            if comp_size > 0 && comp_size != 0xFFFF_FFFF {
                let comp_end = (data_start + comp_size).min(data.len());
                let raw = &data[data_start..comp_end];
                let content = match method {
                    0 => Some(raw.to_vec()),
                    8 => inflate_limited(raw),
                    _ => None,
                };
                (content, comp_end)
            } else if has_descriptor {
                // 크기를 모르는 스트리밍 zip: 디스크립터/다음 헤더로 경계를 찾는다.
                match method {
                    8 => {
                        let mut dec = flate2::read::DeflateDecoder::new(&data[data_start..]);
                        let mut buf = Vec::new();
                        match dec.read_to_end(&mut buf) {
                            Ok(_) => {
                                let used = dec.total_in() as usize;
                                (Some(buf), skip_descriptor(data, data_start + used))
                            }
                            Err(_) => (None, data_start + 1),
                        }
                    }
                    0 => {
                        // 저장 항목은 PK\x07\x08 디스크립터 앞까지가 내용이다.
                        match find_subslice(&data[data_start..], b"PK\x07\x08") {
                            Some(i) => (Some(data[data_start..data_start + i].to_vec()),
                                        skip_descriptor(data, data_start + i)),
                            None => (None, data_start + 1),
                        }
                    }
                    _ => (None, data_start + 1),
                }
            } else if comp_size == 0 && method == 0 {
                (Some(Vec::new()), data_start)
            } else {
                (None, data_start + 1)
            };
        if let Some(content) = content {
            // CRC가 기록돼 있으면 맞는 항목만 살린다 (깨진 내용 복구 방지).
            let crc_ok = crc == 0
                || u32::from_str_radix(&crc32_hex(&content), 16).unwrap_or(0) == crc;
            if crc_ok && seen.insert(name.clone()) {
                if zw.start_file(&name, zip::write::SimpleFileOptions::default()).is_ok()
                    && zw.write_all(&content).is_ok() {
                    files += 1;
                    bytes += content.len() as u64;
                }
            }
        }
        pos = if next_pos > pos { next_pos } else { pos + 1 };
    }
    zw.finish().map_err(err)?;
    if files == 0 {
        if encrypted_seen {
            return Err("암호가 걸린 zip은 복구할 수 없어요".into());
        }
        return Err("복구할 수 있는 항목을 찾지 못했어요".into());
    }
    Ok((files, bytes))
}

fn inflate_limited(raw: &[u8]) -> Option<Vec<u8>> {
    let mut dec = flate2::read::DeflateDecoder::new(raw);
    let mut buf = Vec::new();
    // 압축 폭탄 항목이 메모리를 다 먹지 않게 상한을 둔다.
    let mut limited = Read::by_ref(&mut dec).take(2 * 1024 * 1024 * 1024);
    limited.read_to_end(&mut buf).ok().map(|_| buf)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn skip_descriptor(data: &[u8], mut pos: usize) -> usize {
    // 데이터 디스크립터: [PK\x07\x08] crc(4) comp(4) size(4)
    if pos + 4 <= data.len() && &data[pos..pos + 4] == b"PK\x07\x08" {
        pos += 4;
    }
    (pos + 12).min(data.len())
}

pub fn search_contents(path: &Path, query: &str) -> ZResult<Vec<String>> {
    let normalized = first_part_path(path);
    let path = normalized.as_path();
    let format = detect(path)?;
    let q = query.to_lowercase();
    let mut hits = Vec::new();
    let mut check = |name: &str, data: &[u8]| {
        if String::from_utf8_lossy(data).to_lowercase().contains(&q) {
            hits.push(name.to_string());
        }
    };
    match format {
        Format::Zip => {
            let file = File::open(path).map_err(err)?;
            let mut ar = zip::ZipArchive::new(file).map_err(err)?;
            for i in 0..ar.len() {
                let (name, is_dir, size, encrypted) = {
                    let f = ar.by_index_raw(i).map_err(err)?;
                    (f.name().to_string(), f.is_dir(), f.size(), f.encrypted())
                };
                if is_dir || size >= 5 * 1024 * 1024 { continue; }
                if encrypted {
                    return Err("암호가 걸린 zip은 내용 검색을 할 수 없어요".into());
                }
                let mut f = ar.by_index(i).map_err(err)?;
                let mut data = Vec::new();
                f.read_to_end(&mut data).map_err(err)?;
                check(&name, &data);
            }
        }
        f if f.is_tar_family() => {
            let mut ar = tar::Archive::new(tar_reader(path, f)?);
            for e in ar.entries().map_err(err)? {
                let mut e = e.map_err(err)?;
                let et = e.header().entry_type();
                if et.is_symlink() {
                    let name = e.path().map_err(err)?.to_string_lossy().into_owned();
                    if let Some(target) = e.link_name().map_err(err)? {
                        check(&name, target.to_string_lossy().as_bytes());
                    }
                    continue;
                }
                if !et.is_file() && !et.is_gnu_sparse() { continue; }
                if e.header().size().unwrap_or(0) >= 5 * 1024 * 1024 { continue; }
                let name = e.path().map_err(err)?.to_string_lossy().into_owned();
                let mut data = Vec::new();
                e.read_to_end(&mut data).map_err(err)?;
                check(&name, &data);
            }
        }
        _ => {
            let info = list(path)?;
            for e in info.entries.iter().filter(|e| !e.is_dir && e.size < 5 * 1024 * 1024) {
                if let Ok(data) = read_entry_bytes(path, &e.name) {
                    check(&e.name, &data);
                }
            }
        }
    }
    Ok(hits)
}

pub fn find_duplicates(path: &Path) -> ZResult<Vec<Vec<String>>> {
    let manifest = checksum_manifest(path)?;
    let mut by_hash: HashMap<String, Vec<String>> = HashMap::new();
    for line in manifest { by_hash.entry(line.sha256).or_default().push(line.name); }
    Ok(by_hash.into_values().filter(|v| v.len() > 1).collect())
}
