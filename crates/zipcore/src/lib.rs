//! OMA-Zip 핵심 로직: 압축 목록/풀기/만들기/추가/삭제/테스트.
//! 지원: zip(jar), tar, tar.gz(tgz), tar.bz2(tbz2), tar.xz(txz), tar.zst(tzst),
//!       gz/bz2/xz/zst 단일 파일. 7z/rar는 시스템 7z 또는 bsdtar가 있으면 목록/풀기만.

use rayon::prelude::*;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::{Component, Path, PathBuf};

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

/// 병렬 작업에 쓸 코어 수. 최소 1, 최대 32.
pub fn thread_count() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 32)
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
        }
    }
    pub fn is_tar_family(&self) -> bool {
        matches!(
            self,
            Format::Tar | Format::TarGz | Format::TarBz2 | Format::TarXz | Format::TarZst
        )
    }
    pub fn is_single(&self) -> bool {
        matches!(self, Format::Gz | Format::Bz2 | Format::Xz | Format::Zst)
    }
}

pub fn detect(path: &Path) -> ZResult<Format> {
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
    } else if name.ends_with(".7z") || name.ends_with(".rar") {
        Format::External
    } else {
        return Err(format!("지원하지 않는 압축 형식입니다: {name}"));
    };
    Ok(f)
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
        | Format::TarZst => Ok(f),
        _ => Err("새 압축은 zip, tar, tar.gz, tar.bz2, tar.xz, tar.zst 만 만들 수 있습니다".into()),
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

fn write_overwrite(dest: &Path, reader: &mut dyn Read) -> io::Result<u64> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // 중복 여부 묻지 않고 바로 덮어쓴다. 기존이 폴더면 지우고 파일로.
    if dest.is_dir() {
        std::fs::remove_dir_all(dest)?;
    }
    let mut out = File::create(dest)?;
    let n = io::copy(reader, &mut out)?;
    Ok(n)
}

// ---------- 목록 ----------

pub fn list(path: &Path) -> ZResult<ArchiveInfo> {
    let format = detect(path)?;
    let entries = match format {
        Format::Zip => list_zip(path)?,
        f if f.is_tar_family() => list_tar(path, f)?,
        f if f.is_single() => vec![single_entry(path, f)?],
        Format::External => list_external(path)?,
        _ => unreachable!(),
    };
    let total_size = entries.iter().map(|e| e.size).sum();
    let total_compressed = entries.iter().map(|e| e.compressed).sum();
    Ok(ArchiveInfo {
        path: path.to_string_lossy().into_owned(),
        format: format.label().into(),
        entries,
        total_size,
        total_compressed,
    })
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
        let f = ar.by_index(i).map_err(err)?;
        out.push(Entry {
            name: f.name().to_string(),
            size: f.size(),
            compressed: f.compressed_size(),
            modified: zip_modified(&f),
            is_dir: f.is_dir(),
            method: format!("{:?}", f.compression()),
        });
    }
    Ok(out)
}

fn tar_reader(path: &Path, format: Format) -> ZResult<Box<dyn Read>> {
    let file = File::open(path).map_err(err)?;
    let r: Box<dyn Read> = match format {
        Format::Tar => Box::new(file),
        Format::TarGz => Box::new(flate2::read::MultiGzDecoder::new(file)),
        Format::TarBz2 => Box::new(bzip2::read::MultiBzDecoder::new(file)),
        Format::TarXz => Box::new(xz2::read::XzDecoder::new(file)),
        Format::TarZst => Box::new(zstd::Decoder::new(file).map_err(err)?),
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
        });
    }
    Ok(out)
}

fn single_inner_name(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    for ext in [".gz", ".bz2", ".xz", ".zst"] {
        if let Some(stripped) = name.to_lowercase().strip_suffix(ext) {
            return name[..stripped.len()].to_string();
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
    })
}

fn single_decoder(path: &Path, format: Format) -> ZResult<Box<dyn Read>> {
    let file = File::open(path).map_err(err)?;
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
    extract_inner(path, selected, dest, None)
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
    extract_inner(path, selected, dest, strip)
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
) -> ZResult<ExtractResult> {
    let format = detect(path)?;
    std::fs::create_dir_all(dest).map_err(err)?;
    let filter: Option<HashSet<String>> = selected.map(|v| v.into_iter().collect());
    let (files, bytes) = match format {
        Format::Zip => extract_zip(path, &filter, dest, &strip)?,
        f if f.is_tar_family() => extract_tar(path, f, &filter, dest, &strip)?,
        f if f.is_single() => {
            let name = single_inner_name(path);
            if wanted(&filter, &name) {
                let mut dec = single_decoder(path, f)?;
                let n = write_overwrite(&dest.join(&name), &mut dec).map_err(err)?;
                (1, n)
            } else {
                (0, 0)
            }
        }
        Format::External => extract_external(path, &filter, dest, &strip)?,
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
) -> ZResult<(usize, u64)> {
    // 1) 목록만 먼저 훑어 풀 항목을 정한다 (폴더는 여기서 만들어 둔다).
    struct Job {
        index: usize,
        out_path: PathBuf,
        modified: i64,
        mode: u32,
    }
    let mut jobs: Vec<Job> = Vec::new();
    {
        let file = File::open(path).map_err(err)?;
        let mut ar = zip::ZipArchive::new(file).map_err(err)?;
        // 같은 이름이 여러 번 있으면 마지막 것만 남긴다 (순차 풀기와 같은 결과,
        // 병렬로 같은 파일을 동시에 쓰는 충돌 방지).
        let mut last_index: HashMap<String, usize> = HashMap::new();
        for i in 0..ar.len() {
            let f = ar.by_index(i).map_err(err)?;
            if !f.is_dir() {
                last_index.insert(f.name().to_string(), i);
            }
        }
        for i in 0..ar.len() {
            let f = ar.by_index(i).map_err(err)?;
            let name = f.name().to_string();
            if !wanted(filter, &name) {
                continue;
            }
            let Some(rel) = safe_rel(&name) else {
                continue;
            };
            let Some(rel) = strip_rel(&rel, strip) else {
                continue; // 벗겨낸 최상위 폴더 자체
            };
            let out_path = dest.join(&rel);
            if f.is_dir() {
                std::fs::create_dir_all(&out_path).map_err(err)?;
                continue;
            }
            if last_index.get(&name) != Some(&i) {
                continue;
            }
            jobs.push(Job {
                index: i,
                out_path,
                modified: zip_modified(&f),
                mode: f.unix_mode().unwrap_or(0),
            });
        }
    }
    // 2) 파일마다 스레드가 각자 압축을 열어 병렬로 푼다 (멀티코어).
    //    묻지 않고 덮어쓰기는 write_overwrite가 그대로 한다.
    let results: Vec<ZResult<u64>> = jobs
        .par_iter()
        .map(|job| {
            let file = File::open(path).map_err(err)?;
            let mut ar = zip::ZipArchive::new(file).map_err(err)?;
            let mut f = ar.by_index(job.index).map_err(err)?;
            let n = write_overwrite(&job.out_path, &mut f).map_err(err)?;
            set_mode(&job.out_path, job.mode);
            set_mtime(&job.out_path, job.modified);
            Ok(n)
        })
        .collect();
    let mut bytes = 0u64;
    for r in results {
        bytes += r?;
    }
    Ok((jobs.len(), bytes))
}

fn extract_tar(
    path: &Path,
    format: Format,
    filter: &Option<HashSet<String>>,
    dest: &Path,
    strip: &Option<String>,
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
            std::fs::create_dir_all(&out_path).map_err(err)?;
            continue;
        }
        // 심볼릭/하드 링크는 건너뛴다 (경로 탈출 방지)
        if !e.header().entry_type().is_file() {
            continue;
        }
        let modified = e.header().mtime().unwrap_or(0) as i64;
        let mode = e.header().mode().unwrap_or(0);
        bytes += write_overwrite(&out_path, &mut e).map_err(err)?;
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
    let format = create_format(dest)?;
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
    let (files, bytes) = match format {
        Format::Zip => create_zip(&tmp, &inputs),
        f => create_tar(&tmp, &inputs, f),
    }?;
    std::fs::rename(&tmp, dest).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        err(e)
    })?;
    Ok(ExtractResult {
        files,
        bytes,
        dest: dest.to_string_lossy().into_owned(),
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

/// (디스크 경로, 압축 안 이름) 목록으로 펼친다.
fn expand_inputs(inputs: &[PathBuf]) -> ZResult<Vec<(PathBuf, String, bool)>> {
    let mut out = Vec::new();
    for input in inputs {
        if !input.exists() {
            return Err(format!("없는 파일입니다: {}", input.display()));
        }
        let base = input
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .ok_or_else(|| format!("이름을 알 수 없습니다: {}", input.display()))?;
        if input.is_dir() {
            out.push((input.clone(), format!("{base}/"), true));
            for e in walkdir::WalkDir::new(input).sort_by_file_name() {
                let e = e.map_err(err)?;
                if e.path() == input.as_path() {
                    continue;
                }
                let rel = e.path().strip_prefix(input).map_err(err)?;
                let arc = format!("{base}/{}", rel.to_string_lossy().replace('\\', "/"));
                if e.file_type().is_dir() {
                    out.push((e.path().to_path_buf(), format!("{arc}/"), true));
                } else if e.file_type().is_file() {
                    out.push((e.path().to_path_buf(), arc, false));
                }
                // 심볼릭 링크는 건너뜀
            }
        } else {
            out.push((input.clone(), base, false));
        }
    }
    Ok(out)
}

fn zip_file_options(disk: &Path) -> zip::write::SimpleFileOptions {
    let meta = std::fs::metadata(disk).ok();
    let mut opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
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
    let dir = parent.join(format!(
        ".bufflozip-frag-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).map_err(err)?;
    Ok(dir)
}

fn create_zip(dest: &Path, inputs: &[PathBuf]) -> ZResult<(usize, u64)> {
    let items = expand_inputs(inputs)?;
    // 파일마다 스레드가 따로 압축해 조각 zip으로 만들고(멀티코어),
    // 마지막에 압축된 상태 그대로 이어 붙인다(raw copy라 다시 압축 안 함).
    let frag_dir = fragment_dir(dest)?;
    let result = (|| -> ZResult<(usize, u64)> {
        let file_items: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(_, (_, _, is_dir))| !is_dir)
            .map(|(i, _)| i)
            .collect();
        let fragments: Vec<ZResult<(usize, PathBuf, u64)>> = file_items
            .par_iter()
            .map(|&i| {
                let (disk, arc, _) = &items[i];
                let frag = frag_dir.join(format!("{i}.zip"));
                let file = File::create(&frag).map_err(err)?;
                let mut zw = zip::ZipWriter::new(file);
                zw.start_file(arc, zip_file_options(disk)).map_err(err)?;
                let mut f = File::open(disk).map_err(err)?;
                let n = io::copy(&mut f, &mut zw).map_err(err)?;
                zw.finish().map_err(err)?;
                Ok((i, frag, n))
            })
            .collect();
        let mut frag_map: HashMap<usize, PathBuf> = HashMap::new();
        let mut bytes = 0u64;
        for r in fragments {
            let (i, frag, n) = r?;
            frag_map.insert(i, frag);
            bytes += n;
        }
        let file = File::create(dest).map_err(err)?;
        let mut zw = zip::ZipWriter::new(file);
        let mut files = 0usize;
        for (i, (disk, arc, is_dir)) in items.iter().enumerate() {
            if *is_dir {
                zw.add_directory(arc, zip_file_options(disk)).map_err(err)?;
            } else {
                let frag = frag_map.get(&i).ok_or("압축 조각이 없습니다")?;
                let frag_file = File::open(frag).map_err(err)?;
                let mut frag_ar = zip::ZipArchive::new(frag_file).map_err(err)?;
                let entry = frag_ar.by_index(0).map_err(err)?;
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
            let _ = enc.multithread(thread_count() as u32);
            Box::new(enc.auto_finish())
        }
        _ => return Err("tar 형식이 아닙니다".into()),
    };
    Ok(writer)
}

/// 큰 파일을 조각으로 나눠 코어마다 gzip/bzip2 멤버로 압축한 뒤 이어 붙인다.
/// gzip/bzip2는 멤버를 이어 붙인 파일이 표준이라 일반 도구로도 풀리고,
/// 우리 읽기도 MultiGzDecoder/MultiBzDecoder로 전부 읽는다.
fn parallel_compress_file(src: &Path, dest: &Path, format: Format) -> ZResult<()> {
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
                        io::copy(&mut limited, &mut enc).map_err(err)?;
                        enc.finish().map_err(err)?;
                    }
                    Format::TarBz2 => {
                        let mut enc =
                            bzip2::write::BzEncoder::new(out, bzip2::Compression::default());
                        io::copy(&mut limited, &mut enc).map_err(err)?;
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

fn write_tar(dest: &Path, inputs: &[PathBuf], format: Format) -> ZResult<(usize, u64)> {
    let file = File::create(dest).map_err(err)?;
    let mut builder = tar::Builder::new(tar_writer(format, file)?);
    let items = expand_inputs(inputs)?;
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
        } else {
            let mut f = File::open(disk).map_err(err)?;
            bytes += f.metadata().map(|m| m.len()).unwrap_or(0);
            builder.append_file(arc, &mut f).map_err(err)?;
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

fn create_tar(dest: &Path, inputs: &[PathBuf], format: Format) -> ZResult<(usize, u64)> {
    if matches!(format, Format::TarGz | Format::TarBz2) {
        // 먼저 plain tar를 만들고 조각 병렬 압축한다 (멀티코어).
        let plain = PathBuf::from(format!("{}.plain-tar", dest.display()));
        let result = write_tar(&plain, inputs, Format::Tar)
            .and_then(|r| parallel_compress_file(&plain, dest, format).map(|_| r));
        let _ = std::fs::remove_file(&plain);
        result
    } else {
        write_tar(dest, inputs, format)
    }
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
    let format = detect(archive)?;
    if format == Format::External || format.is_single() {
        return Err("이 형식은 추가/삭제를 지원하지 않습니다 (zip, tar 계열만 가능)".into());
    }
    let tmpdir = std::env::temp_dir().join(format!(
        "bufflozip-repack-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&tmpdir).map_err(err)?;
    let result = (|| -> ZResult<()> {
        extract(archive, None, &tmpdir)?;
        // 삭제
        for name in delete {
            if let Some(rel) = safe_rel(name) {
                let p = tmpdir.join(rel);
                if p.is_dir() {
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
    if input.is_dir() {
        for e in walkdir::WalkDir::new(input) {
            let e = e.map_err(err)?;
            let rel = e.path().strip_prefix(input).map_err(err)?;
            let out = target.join(rel);
            if e.file_type().is_dir() {
                std::fs::create_dir_all(&out).map_err(err)?;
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
    let format = detect(path)?;
    let mut count = 0usize;
    let mut bytes = 0u64;
    match format {
        Format::Zip => {
            let file = File::open(path).map_err(err)?;
            let mut ar = zip::ZipArchive::new(file).map_err(err)?;
            for i in 0..ar.len() {
                let mut f = ar.by_index(i).map_err(err)?;
                if !f.is_dir() {
                    bytes += io::copy(&mut f, &mut io::sink()).map_err(err)?;
                    count += 1;
                }
            }
        }
        f if f.is_tar_family() => {
            let mut ar = tar::Archive::new(tar_reader(path, f)?);
            for e in ar.entries().map_err(err)? {
                let mut e = e.map_err(err)?;
                if e.header().entry_type().is_file() {
                    bytes += io::copy(&mut e, &mut io::sink()).map_err(err)?;
                    count += 1;
                }
            }
        }
        f if f.is_single() => {
            let mut dec = single_decoder(path, f)?;
            bytes = io::copy(&mut dec, &mut io::sink()).map_err(err)?;
            count = 1;
        }
        Format::External => {
            let info = list_external(path)?;
            count = info.iter().filter(|e| !e.is_dir).count();
            bytes = info.iter().map(|e| e.size).sum();
        }
        _ => unreachable!(),
    }
    Ok(format!("정상: 파일 {count}개, {bytes}바이트 확인"))
}

// ---------- 7z/rar (시스템 도구) ----------

fn external_tool() -> Option<&'static str> {
    for tool in ["7z", "7zz", "bsdtar"] {
        if std::process::Command::new(tool)
            .arg("--help")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok()
        {
            return Some(tool);
        }
    }
    None
}

fn list_external(path: &Path) -> ZResult<Vec<Entry>> {
    let tool = external_tool()
        .ok_or("7z/rar를 열려면 p7zip(7z) 또는 bsdtar가 필요합니다. 설치 후 다시 시도하세요")?;
    let mut out = Vec::new();
    if tool == "bsdtar" {
        let res = std::process::Command::new(tool)
            .args(["-tvf"])
            .arg(path)
            .output()
            .map_err(err)?;
        if !res.status.success() {
            return Err(String::from_utf8_lossy(&res.stderr).into_owned());
        }
        for line in String::from_utf8_lossy(&res.stdout).lines() {
            // -rw-r--r--  0 user group  size date time name
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 9 {
                continue;
            }
            let name = parts[8..].join(" ");
            let is_dir = line.starts_with('d') || name.ends_with('/');
            out.push(Entry {
                name,
                size: parts[4].parse().unwrap_or(0),
                compressed: 0,
                modified: 0,
                is_dir,
                method: "7Z/RAR".into(),
            });
        }
    } else {
        let res = std::process::Command::new(tool)
            .args(["l", "-slt"])
            .arg(path)
            .output()
            .map_err(err)?;
        if !res.status.success() {
            return Err(String::from_utf8_lossy(&res.stderr).into_owned());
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
                match k.trim() {
                    "Path" => {
                        if let Some(e) = cur.take() {
                            out.push(e);
                        }
                        cur = Some(Entry {
                            name: v.trim().to_string(),
                            size: 0,
                            compressed: 0,
                            modified: 0,
                            is_dir: false,
                            method: "7Z/RAR".into(),
                        });
                    }
                    "Size" => {
                        if let Some(e) = &mut cur {
                            e.size = v.trim().parse().unwrap_or(0);
                        }
                    }
                    "Packed Size" => {
                        if let Some(e) = &mut cur {
                            e.compressed = v.trim().parse().unwrap_or(0);
                        }
                    }
                    "Folder" => {
                        if let Some(e) = &mut cur {
                            e.is_dir = v.trim() == "+";
                            if e.is_dir && !e.name.ends_with('/') {
                                e.name.push('/');
                            }
                        }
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

fn move_merge(src: &Path, dest: &Path) -> ZResult<()> {
    // src 내용을 dest로 옮기며 묻지 않고 덮어쓴다 (폴더는 합친다).
    if src.is_dir() {
        std::fs::create_dir_all(dest).map_err(err)?;
        for e in std::fs::read_dir(src).map_err(err)? {
            let e = e.map_err(err)?;
            move_merge(&e.path(), &dest.join(e.file_name()))?;
        }
        let _ = std::fs::remove_dir(src);
        Ok(())
    } else {
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(err)?;
        }
        if dest.is_dir() {
            std::fs::remove_dir_all(dest).map_err(err)?;
        }
        if std::fs::rename(src, dest).is_err() {
            std::fs::copy(src, dest).map_err(err)?;
            let _ = std::fs::remove_file(src);
        }
        Ok(())
    }
}

fn extract_external(
    path: &Path,
    filter: &Option<HashSet<String>>,
    dest: &Path,
    strip: &Option<String>,
) -> ZResult<(usize, u64)> {
    // 벗길 접두사가 있으면 임시 폴더에 풀고 내용만 dest로 합친다.
    if let Some(prefix) = strip {
        let tmp = dest.join(format!(".bufflozip-strip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).map_err(err)?;
        let result = extract_external(path, filter, &tmp, &None).and_then(|r| {
            let inner = tmp.join(prefix.trim_end_matches('/'));
            if inner.is_dir() {
                move_merge(&inner, dest)?;
            } else {
                // 접두사 폴더가 없으면 푼 것 전체를 합친다
                move_merge(&tmp, dest)?;
                return Ok(r);
            }
            Ok(r)
        });
        let _ = std::fs::remove_dir_all(&tmp);
        return result;
    }
    let tool = external_tool()
        .ok_or("7z/rar를 풀려면 p7zip(7z) 또는 bsdtar가 필요합니다. 설치 후 다시 시도하세요")?;
    // 선택 항목이 있으면 이름 목록을 넘긴다. 묻지 않고 덮어쓰기(-y / bsdtar 기본).
    let selected: Vec<String> = match filter {
        None => Vec::new(),
        Some(set) => set.iter().cloned().collect(),
    };
    let status = if tool == "bsdtar" {
        let mut cmd = std::process::Command::new(tool);
        cmd.args(["-xf"]).arg(path).arg("-C").arg(dest);
        for s in &selected {
            cmd.arg(s.trim_end_matches('/'));
        }
        cmd.status().map_err(err)?
    } else {
        let mut cmd = std::process::Command::new(tool);
        cmd.args(["x", "-y"])
            .arg(format!("-o{}", dest.display()))
            .arg(path);
        for s in &selected {
            cmd.arg(s.trim_end_matches('/'));
        }
        cmd.stdout(std::process::Stdio::null())
            .status()
            .map_err(err)?
    };
    if !status.success() {
        return Err(format!("{tool} 풀기 실패 (종료 코드 {:?})", status.code()));
    }
    // 결과 집계: dest 아래 파일 수/크기 (선택 시 근사치)
    let mut files = 0usize;
    let mut bytes = 0u64;
    for e in walkdir::WalkDir::new(dest) {
        if let Ok(e) = e {
            if e.file_type().is_file() {
                files += 1;
                bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    Ok((files, bytes))
}

/// 파일이 압축 파일인지 확장자로 판단 (드래그앤드롭 분기용)
pub fn is_archive_name(name: &str) -> bool {
    detect(Path::new(name)).is_ok()
}

// Seek를 쓰는 zip 쓰기 경로에서 경고 방지용 (ZipWriter finish 등)
#[allow(dead_code)]
fn _seek_marker<T: Seek>(_: &T) {}
