use std::fs;
use std::path::{Path, PathBuf};
use zipcore::*;

fn setup(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bufflozip-test-{}-{tag}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src/sub")).unwrap();
    fs::write(dir.join("src/hello.txt"), "안녕 OMA-Zip\n".repeat(50)).unwrap();
    fs::write(dir.join("src/sub/data.bin"), vec![7u8; 5000]).unwrap();
    fs::write(dir.join("top.txt"), "top file").unwrap();
    dir
}

fn roundtrip(ext: &str) {
    let dir = setup(ext.replace('.', "_").as_str());
    let archive = dir.join(format!("out.{ext}"));
    let inputs = vec![dir.join("src"), dir.join("top.txt")];
    let r = create(&archive, &inputs).unwrap();
    assert_eq!(r.files, 3, "{ext} 만든 파일 수");

    let info = list(&archive).unwrap();
    let names: Vec<&str> = info.entries.iter().map(|e| e.name.as_str()).collect();
    assert!(names.contains(&"src/hello.txt"), "{ext} 목록 {names:?}");
    assert!(names.contains(&"src/sub/data.bin"), "{ext} 목록 {names:?}");
    assert!(names.contains(&"top.txt"), "{ext} 목록 {names:?}");

    // 전체 풀기 + 덮어쓰기 (묻지 않음)
    let dest = dir.join("dest");
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("top.txt"), "옛 내용").unwrap();
    let r = extract(&archive, None, &dest).unwrap();
    assert_eq!(r.files, 3);
    assert_eq!(
        fs::read_to_string(dest.join("top.txt")).unwrap(),
        "top file"
    );
    assert_eq!(
        fs::read(dest.join("src/sub/data.bin")).unwrap(),
        vec![7u8; 5000]
    );

    // 선택 풀기 (폴더 선택 = 아래 전부)
    let dest2 = dir.join("dest2");
    let r = extract(&archive, Some(vec!["src/sub/".into()]), &dest2).unwrap();
    assert_eq!(r.files, 1);
    assert!(dest2.join("src/sub/data.bin").exists());
    assert!(!dest2.join("top.txt").exists());

    // 테스트
    assert!(test_archive(&archive).unwrap().contains("정상"));

    // 추가 + 삭제
    fs::write(dir.join("new.txt"), "new").unwrap();
    let info = add_files(&archive, &[dir.join("new.txt")]).unwrap();
    assert!(
        info.entries.iter().any(|e| e.name == "new.txt"),
        "{ext} 추가"
    );
    let info = delete_entries(&archive, &["top.txt".into(), "src/sub/".into()]).unwrap();
    assert!(
        !info.entries.iter().any(|e| e.name == "top.txt"),
        "{ext} 삭제"
    );
    assert!(
        !info.entries.iter().any(|e| e.name == "src/sub/data.bin"),
        "{ext} 폴더 삭제"
    );
    assert!(info.entries.iter().any(|e| e.name == "src/hello.txt"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn zip_roundtrip() {
    roundtrip("zip");
}
#[test]
fn tar_roundtrip() {
    roundtrip("tar");
}
#[test]
fn targz_roundtrip() {
    roundtrip("tar.gz");
}
#[test]
fn tarbz2_roundtrip() {
    roundtrip("tar.bz2");
}
#[test]
fn tarxz_roundtrip() {
    roundtrip("tar.xz");
}
#[test]
fn tarzst_roundtrip() {
    roundtrip("tar.zst");
}

#[test]
fn single_gz() {
    let dir = setup("gz");
    // gzip 단일 파일 직접 만들기
    let gz = dir.join("note.txt.gz");
    {
        use std::io::Write;
        let f = fs::File::create(&gz).unwrap();
        let mut enc = flate2::write::GzEncoder::new(f, flate2::Compression::default());
        enc.write_all(b"single file content").unwrap();
        enc.finish().unwrap();
    }
    let info = list(&gz).unwrap();
    assert_eq!(info.entries.len(), 1);
    assert_eq!(info.entries[0].name, "note.txt");
    let dest = dir.join("out");
    extract(&gz, None, &dest).unwrap();
    assert_eq!(
        fs::read_to_string(dest.join("note.txt")).unwrap(),
        "single file content"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn path_traversal_blocked() {
    assert!(safe_rel("../evil.txt").is_none());
    assert!(safe_rel("/etc/passwd").is_none());
    assert_eq!(safe_rel("a/b.txt").unwrap(), Path::new("a/b.txt"));
}

#[test]
fn parallel_many_and_large() {
    // 파일 많이 + 큰 파일: zip 병렬 압축/풀기, tar.gz/tar.bz2 조각 병렬 압축 확인
    let dir = setup("parallel");
    let many = dir.join("many");
    fs::create_dir_all(&many).unwrap();
    for i in 0..40 {
        fs::write(
            many.join(format!("f{i:02}.txt")),
            format!("파일 {i} ").repeat(2000),
        )
        .unwrap();
    }
    // 9MB짜리 (조각 4MB 기준 gzip 멤버가 여러 개 생김)
    let big: Vec<u8> = (0..9 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
    fs::write(many.join("big.bin"), &big).unwrap();

    for ext in ["zip", "tar.gz", "tar.bz2", "tar.xz", "tar.zst"] {
        let archive = dir.join(format!("par.{ext}"));
        let r = create(&archive, &[many.clone()]).unwrap();
        assert_eq!(r.files, 41, "{ext}");
        assert!(r.threads >= 1, "{ext} threads");
        let dest = dir.join(format!("out-{ext}"));
        let r = extract(&archive, None, &dest).unwrap();
        assert_eq!(r.files, 41, "{ext} 풀기");
        assert_eq!(
            fs::read(dest.join("many/big.bin")).unwrap(),
            big,
            "{ext} 큰 파일 내용"
        );
        assert!(
            test_archive(&archive).unwrap().contains("정상"),
            "{ext} 테스트"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn extract_smart_strips_single_top_folder() {
    let dir = setup("smart");
    // 최상위 폴더 하나뿐인 압축 (bufflozip.zip 안 bufflozip/... 상황)
    let archive = dir.join("single.zip");
    create(&archive, &[dir.join("src")]).unwrap();

    // 전체 풀기: dest/src/...가 아니라 dest/...에 내용만
    let dest = dir.join("slot");
    let r = extract_smart(&archive, None, &dest).unwrap();
    assert_eq!(r.stripped, "src/");
    assert!(dest.join("hello.txt").exists(), "내용만 풀려야 함");
    assert!(dest.join("sub/data.bin").exists());
    assert!(!dest.join("src").exists(), "중복 폴더가 생기면 안 됨");

    // 루트 폴더 하나 선택: 내용만
    let dest2 = dir.join("slot2");
    let r = extract_smart(&archive, Some(vec!["src/".into()]), &dest2).unwrap();
    assert_eq!(r.stripped, "src/");
    assert!(dest2.join("hello.txt").exists());
    assert!(!dest2.join("src").exists());

    // 하위 폴더 선택: 공통 부모(src/)만 벗기고 폴더는 유지
    let dest3 = dir.join("slot3");
    let r = extract_smart(&archive, Some(vec!["src/sub/".into()]), &dest3).unwrap();
    assert_eq!(r.stripped, "src/");
    assert!(dest3.join("sub/data.bin").exists());
    assert!(!dest3.join("src").exists());

    // 파일 하나 선택: 파일만 바로
    let dest4 = dir.join("slot4");
    extract_smart(&archive, Some(vec!["src/hello.txt".into()]), &dest4).unwrap();
    assert!(dest4.join("hello.txt").exists());
    assert!(!dest4.join("src").exists());

    // 원래 extract는 구조 그대로 (다시 포장/열기용)
    let dest5 = dir.join("exact");
    extract(&archive, None, &dest5).unwrap();
    assert!(dest5.join("src/hello.txt").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn extract_smart_keeps_structure_with_root_files() {
    let dir = setup("smart2");
    let archive = dir.join("mixed.zip");
    create(&archive, &[dir.join("src"), dir.join("top.txt")]).unwrap();
    let dest = dir.join("slot");
    let r = extract_smart(&archive, None, &dest).unwrap();
    assert_eq!(r.stripped, "");
    assert!(dest.join("src/hello.txt").exists());
    assert!(dest.join("top.txt").exists());
    let _ = fs::remove_dir_all(&dir);
}

/// 4GB 넘는 희소 파일: zip64와 tar.zst 큰 파일 확인.
/// 무거워서 기본 시험에서는 건너뛴다: cargo test -- --ignored large_sparse
#[test]
#[ignore]
fn large_sparse_zip64_and_tarzst() {
    let dir = setup("large-sparse");
    let big = dir.join("big.bin");
    let size: u64 = 4_400_000_000; // 4GB 초과
    {
        let f = fs::File::create(&big).unwrap();
        f.set_len(size).unwrap(); // 희소 파일 (0으로 채워짐)
    }
    for ext in ["zip", "tar.zst"] {
        let archive = dir.join(format!("big.{ext}"));
        let r = create(&archive, &[big.clone()]).unwrap();
        assert_eq!(r.bytes, size, "{ext} 만든 바이트");
        let info = list(&archive).unwrap();
        assert_eq!(info.entries[0].size, size, "{ext} 목록 크기");
        let dest = dir.join(format!("out-{ext}"));
        let r = extract(&archive, None, &dest).unwrap();
        assert_eq!(r.bytes, size, "{ext} 푼 바이트");
        assert_eq!(fs::metadata(dest.join("big.bin")).unwrap().len(), size);
        let _ = fs::remove_dir_all(&dest);
        let _ = fs::remove_file(&archive);
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn progress_and_cancel() {
    use std::sync::{Arc, Mutex};
    let dir = setup("progress");
    // 8MB 파일 2개: 진행 보고가 바이트 기준으로 와야 한다
    let mut inputs = Vec::new();
    for i in 0..2 {
        let f = dir.join(format!("big{i}.bin"));
        std::fs::write(&f, vec![(i as u8) + 1; 8 * 1024 * 1024]).unwrap();
        inputs.push(f);
    }
    let seen: Arc<Mutex<Vec<zipcore::Progress>>> = Arc::new(Mutex::new(Vec::new()));
    let seen2 = seen.clone();
    let job = zipcore::JobControl::new(move |p| seen2.lock().unwrap().push(p));
    let dest = dir.join("out.zip");
    let r = zipcore::create_with_progress(&dest, &inputs, Some(job)).unwrap();
    assert_eq!(r.files, 2);
    let reports = seen.lock().unwrap();
    assert!(!reports.is_empty(), "진행 보고가 없음");
    let last = reports.last().unwrap();
    assert_eq!(last.total_bytes, 16 * 1024 * 1024);
    assert_eq!(last.total_files, 2);
    assert!(last.done_bytes > 0 && last.done_bytes <= last.total_bytes);
    assert!(reports.iter().any(|p| !p.current.is_empty()), "현재 파일 보고 없음");
    drop(reports);

    // 풀기도 같은 보고
    let seen3: Arc<Mutex<Vec<zipcore::Progress>>> = Arc::new(Mutex::new(Vec::new()));
    let seen4 = seen3.clone();
    let job = zipcore::JobControl::new(move |p| seen4.lock().unwrap().push(p));
    let out = dir.join("extracted");
    zipcore::extract_smart_with_progress(&dest, None, &out, Some(job)).unwrap();
    let reports = seen3.lock().unwrap();
    assert_eq!(reports.last().unwrap().total_bytes, 16 * 1024 * 1024);
    drop(reports);

    // 취소: 시작 전에 취소해 두면 오류로 끝나고 결과 파일이 남지 않는다
    let job = zipcore::JobControl::new(|_| {});
    job.cancel();
    let dest2 = dir.join("cancelled.zip");
    let err = zipcore::create_with_progress(&dest2, &inputs, Some(job)).unwrap_err();
    assert!(err.contains("취소"), "취소 오류가 아님: {err}");
    assert!(!dest2.exists(), "취소했는데 결과 파일이 남음");
}

#[test]
fn tarzst_split_level_skip() {
    let dir = setup("zst-options");
    // 이미 압축된 형식(mp4: 무작위 비슷한 내용)과 잘 압축되는 텍스트
    let mut seed = 12345u64;
    let mut rnd = Vec::with_capacity(300_000);
    for _ in 0..300_000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        rnd.push((seed >> 33) as u8);
    }
    fs::write(dir.join("movie.mp4"), &rnd).unwrap();
    fs::write(dir.join("notes.txt"), "압축 잘 되는 글 ".repeat(20000)).unwrap();
    let inputs = vec![dir.join("movie.mp4"), dir.join("notes.txt"), dir.join("src")];

    for level in [1, 3, 9] {
        let archive = dir.join(format!("split{level}.tar.zst"));
        let opts = CreateOptions { split_bytes: 100_000, level, skip_compressed: true, ..Default::default() };
        let r = create_with_options(&archive, &inputs, None, opts).unwrap();
        // 결과는 첫 조각 경로, 조각은 전부 상한 이하, 기준 파일은 없음
        assert!(r.dest.ends_with(".tar.zst.001"), "level {level} dest {}", r.dest);
        assert!(!archive.exists(), "level {level} 기준 파일이 있으면 안 됨");
        let mut parts = 0;
        let mut total = 0u64;
        for i in 1..=99 {
            let part = split_part_path(&archive, i);
            if !part.exists() { break; }
            let len = fs::metadata(&part).unwrap().len();
            assert!(len <= 100_000, "level {level} 조각 {i} 크기 {len}");
            parts += 1; total += len;
        }
        assert!(parts >= 3, "level {level} 조각 수 {parts}");
        // 저장만 한 mp4는 원본보다 작아지지 않는다 (다시 압축 안 함 증거)
        assert!(total >= 300_000, "level {level} 전체 크기 {total}");

        // .002를 열어도 목록/풀기가 .001부터 자동 인식
        let second = split_part_path(&archive, 2);
        let info = list(&second).unwrap();
        assert!(info.path.ends_with(".001"), "목록 경로 {}", info.path);
        let names: Vec<&str> = info.entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"movie.mp4") && names.contains(&"notes.txt"), "{names:?}");
        let dest = dir.join(format!("out{level}"));
        let r = extract(&second, None, &dest).unwrap();
        assert_eq!(r.files, 4, "level {level}");
        assert_eq!(fs::read(dest.join("movie.mp4")).unwrap(), rnd);
        assert!(test_archive(&second).unwrap().contains("정상"));
        // 분할 압축 추가/삭제는 막힌다
        assert!(add_files(&second, &[dir.join("top.txt")]).is_err());
    }

    // 분할 없이 수준+건너뛰기만: 단일 파일로 나오고 풀린다
    let archive = dir.join("single.tar.zst");
    let opts = CreateOptions { split_bytes: 0, level: 1, skip_compressed: true, ..Default::default() };
    let r = create_with_options(&archive, &inputs, None, opts).unwrap();
    assert!(r.dest.ends_with("single.tar.zst"));
    let dest = dir.join("out-single");
    extract(&archive, None, &dest).unwrap();
    assert_eq!(fs::read(dest.join("movie.mp4")).unwrap(), rnd);

    // 잘못된 수준/형식은 오류
    assert!(create_with_options(&dir.join("x.tar.zst"), &inputs, None,
        CreateOptions { split_bytes: 0, level: 5, skip_compressed: false, ..Default::default() }).is_err());
    assert!(create_with_options(&dir.join("x.zip"), &inputs, None,
        CreateOptions { split_bytes: 100_000, level: 3, skip_compressed: false, ..Default::default() }).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn tarzst_options_long_name() {
    let dir = setup("zst-long");
    let long_dir = dir.join("a".repeat(60)).join("b".repeat(60));
    fs::create_dir_all(&long_dir).unwrap();
    fs::write(long_dir.join("deep.txt"), "긴 경로 파일").unwrap();
    let archive = dir.join("long.tar.zst");
    let opts = CreateOptions { split_bytes: 50_000, level: 3, skip_compressed: true, ..Default::default() };
    create_with_options(&archive, &[dir.join("a".repeat(60))], None, opts).unwrap();
    let dest = dir.join("out");
    extract(&split_part_path(&archive, 1), None, &dest).unwrap();
    let found = dest.join("a".repeat(60)).join("b".repeat(60)).join("deep.txt");
    assert_eq!(fs::read_to_string(found).unwrap(), "긴 경로 파일");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v35_aes_sha_conflict_rename_repair() {
    let dir = setup("v35");
    let f = dir.join("a.txt"); std::fs::write(&f, b"hello secret world").unwrap();
    let g = dir.join("b.txt"); std::fs::write(&g, b"hello secret world").unwrap();
    // SHA/CRC 알려진 값
    assert_eq!(zipcore::sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(zipcore::crc32_hex(b"123456789"), "cbf43926");
    // AES-256 zip
    let z = dir.join("secret.zip");
    let opts = zipcore::CreateOptions { password: "pw1234".into(), ..Default::default() };
    zipcore::create_with_options(&z, &[f.clone(), g.clone()], None, opts).unwrap();
    let out = dir.join("out");
    zipcore::extract_zip_password(&z, &out, "pw1234").unwrap();
    assert_eq!(std::fs::read(out.join("a.txt")).unwrap(), b"hello secret world");
    assert!(zipcore::extract_zip_password(&z, &dir.join("out2"), "wrong").is_err());
    // 체크섬·중복·검색·미리보기
    let manifest = zipcore::checksum_manifest(&z).unwrap_or_default();
    let plain = dir.join("plain.zip");
    zipcore::create(&plain, &[f.clone(), g.clone()]).unwrap();
    let manifest = zipcore::checksum_manifest(&plain).unwrap();
    assert_eq!(manifest.len(), 2);
    assert!(zipcore::verify_manifest(&plain, &manifest).unwrap().is_empty());
    assert_eq!(zipcore::find_duplicates(&plain).unwrap().len(), 1);
    assert_eq!(zipcore::search_contents(&plain, "secret").unwrap().len(), 2);
    assert!(zipcore::preview_entry(&plain, "a.txt").unwrap().text.contains("secret"));
    // 이름 변경 + 주석 (raw copy)
    zipcore::rename_entry(&plain, "a.txt", "renamed.txt").unwrap();
    zipcore::set_zip_comment(&plain, "메모").unwrap();
    assert_eq!(zipcore::zip_comment(&plain).unwrap(), "메모");
    assert!(zipcore::list(&plain).unwrap().entries.iter().any(|e| e.name == "renamed.txt"));
    // 충돌 정책 skip/rename/trash
    let dest = dir.join("dest"); std::fs::create_dir_all(&dest).unwrap();
    std::fs::write(dest.join("b.txt"), b"old").unwrap();
    let conflicts = zipcore::extract_conflicts(&plain, None, &dest).unwrap();
    assert_eq!(conflicts.len(), 1);
    zipcore::extract_with_policy(&plain, None, &dest, "skip").unwrap();
    assert_eq!(std::fs::read(dest.join("b.txt")).unwrap(), b"old");
    zipcore::extract_with_policy(&plain, None, &dest, "rename").unwrap();
    assert!(dest.join("b (1).txt").exists());
    zipcore::extract_with_policy(&plain, None, &dest, "trash").unwrap();
    assert!(dest.join(".omazip-trash").exists());
    // Zip Slip 방어
    assert!(zipcore::safe_rel("../evil").is_none());
    assert!(zipcore::safe_rel("/etc/passwd").is_none());
    assert!(zipcore::safe_rel("a/../../b").is_none());
    // 폭탄 보고
    let info = zipcore::list(&plain).unwrap();
    let mut big = info.clone(); big.total_size = 200_000; assert_eq!(zipcore::bomb_report(&big, 1000).level, "주의");
    // 변환 + 분할 합치기/다시 나누기
    let tz = dir.join("plain.tar.zst");
    zipcore::convert_format(&plain, &tz, Default::default()).unwrap();
    assert_eq!(zipcore::list(&tz).unwrap().entries.iter().filter(|e| !e.is_dir).count(), 2);
    let parts = zipcore::split_file(&tz, 100).unwrap();
    assert!(parts.len() >= 1);
    let joined = dir.join("joined.tar.zst");
    zipcore::join_parts(std::path::Path::new(&parts[0]), &joined).unwrap();
    assert_eq!(std::fs::read(&tz).unwrap(), std::fs::read(&joined).unwrap());
    // 손상 zip 복구 (중앙 디렉터리 절단)
    let data = std::fs::read(&plain).unwrap();
    let broken = dir.join("broken.zip");
    std::fs::write(&broken, &data[..data.len() / 2]).unwrap();
    let repaired = dir.join("repaired.zip");
    let r = zipcore::repair_zip(&broken, &repaired).unwrap();
    assert!(r.files >= 1);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn v37_deep_test_fixes() {
    let dir = setup("v37");
    // AES zip 목록이 열려야 한다 (암호 없이도 항목 표시)
    let f = dir.join("a.txt"); fs::write(&f, b"hello secret").unwrap();
    let z = dir.join("secret.zip");
    let opts = CreateOptions { password: "pw1234".into(), ..Default::default() };
    create_with_options(&z, &[f.clone()], None, opts).unwrap();
    let info = list(&z).unwrap();
    assert_eq!(info.entries.len(), 1);
    assert!(info.entries[0].encrypted);
    assert!(extract(&z, None, &dir.join("nopw")).is_err());
    assert!(test_archive(&z).is_err());
    assert!(test_archive_with_password(&z, "pw1234").is_ok());
    assert!(extract_with_password(&z, None, &dir.join("withpw"), "pw1234").is_ok());
    // 결과 파일이 입력 폴더 안에 있어도 재귀 포함되지 않는다
    let folder = dir.join("folder"); fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("x.txt"), b"x".repeat(1000)).unwrap();
    let dest = folder.join("out.zip");
    create(&dest, &[folder.clone()]).unwrap();
    create(&dest, &[folder.clone()]).unwrap();
    invalidate_list_cache(&dest);
    assert!(!list(&dest).unwrap().entries.iter().any(|e| e.name.ends_with("out.zip")));
    // 제외 패턴이 폴더 안쪽까지 적용된다
    let src = dir.join("excl"); fs::create_dir_all(src.join("node_modules")).unwrap();
    fs::write(src.join("keep.txt"), b"k").unwrap();
    fs::write(src.join("debug.log"), b"l").unwrap();
    fs::write(src.join("node_modules/inner.txt"), b"i").unwrap();
    let ez = dir.join("excl.zip");
    let opts = CreateOptions { exclude_patterns: vec!["*.log".into(), "node_modules".into()], ..Default::default() };
    create_with_options(&ez, &[src.clone()], None, opts).unwrap();
    let names: Vec<String> = list(&ez).unwrap().entries.iter().map(|e| e.name.clone()).collect();
    assert!(names.iter().any(|n| n.ends_with("keep.txt")), "{names:?}");
    assert!(!names.iter().any(|n| n.ends_with("debug.log")), "{names:?}");
    assert!(!names.iter().any(|n| n.contains("node_modules")), "{names:?}");
    // 같은 이름 중복 입력은 명확한 오류
    let d1 = dir.join("d1"); let d2 = dir.join("d2");
    fs::create_dir_all(&d1).unwrap(); fs::create_dir_all(&d2).unwrap();
    fs::write(d1.join("same.txt"), b"1").unwrap();
    fs::write(d2.join("same.txt"), b"2").unwrap();
    assert!(create(&dir.join("dup.zip"), &[d1.join("same.txt"), d2.join("same.txt")]).is_err());
    assert!(create(&dir.join("dup.tar"), &[d1.join("same.txt"), d2.join("same.txt")]).is_err());
    // 합친 결과를 조각 자신에 덮을 수 없다
    let plain = dir.join("plain.zip");
    create(&plain, &[f.clone()]).unwrap();
    let parts = split_file(&plain, 64).unwrap();
    assert!(parts.len() > 1);
    assert!(join_parts(std::path::Path::new(&parts[0]), std::path::Path::new(&parts[0])).is_err());
    // 다시 나누면 옛 조각이 남지 않는다
    let parts2 = split_file(&plain, 100_000).unwrap();
    assert_eq!(parts2.len(), 1);
    assert!(!split_part_path(&plain, 2).exists());
    // 손상 복구: 깨진 헤더 뒤 항목도 살리고, 실패하면 결과 파일을 남기지 않는다
    let many = dir.join("many-src"); fs::create_dir_all(&many).unwrap();
    for i in 0..5 { fs::write(many.join(format!("f{i}.txt")), format!("content {i} ").repeat(200)).unwrap(); }
    let mz = dir.join("many.zip");
    create(&mz, &[many]).unwrap();
    let mut data = fs::read(&mz).unwrap();
    // 두 번째 로컬 헤더의 이름 길이를 깨뜨린다
    let second = data.windows(4).skip(4).position(|w| w == b"PK\x03\x04").unwrap() + 4;
    data[second + 26] = 0xFF; data[second + 27] = 0xFF;
    let broken = dir.join("broken.zip"); fs::write(&broken, &data).unwrap();
    let fixed = dir.join("fixed.zip");
    let r = repair_zip(&broken, &fixed).unwrap();
    assert!(r.files >= 3, "recovered {}", r.files);
    let garbage = dir.join("garbage.zip"); fs::write(&garbage, b"not a zip").unwrap();
    let gf = dir.join("garbage-fixed.zip");
    assert!(repair_zip(&garbage, &gf).is_err());
    assert!(!gf.exists());
    // 이름 변경 대상이 이미 있으면 오류, 원본 유지
    let rz = dir.join("rename.zip");
    create(&rz, &[d1.join("same.txt")]).unwrap();
    assert!(rename_entry(&rz, "same.txt", "same.txt").is_ok());
    // 충돌 정책: 빈 폴더 보존 + 알 수 없는 정책 오류
    let psrc = dir.join("pol-src"); fs::create_dir_all(psrc.join("empty-dir")).unwrap();
    fs::write(psrc.join("x.txt"), b"x").unwrap();
    let pz = dir.join("pol.zip"); create(&pz, &[psrc]).unwrap();
    let pout = dir.join("pol-out");
    extract_with_policy(&pz, None, &pout, "skip").unwrap();
    assert!(pout.join("empty-dir").is_dir());
    assert!(extract_with_policy(&pz, None, &dir.join("pol-out2"), "bogus").is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v37_encrypted_7z_roundtrip() {
    if std::process::Command::new("7z").arg("--help")
        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
        .status().is_err() {
        return; // 7z 없는 환경에서는 건너뜀
    }
    let dir = setup("v37-7z");
    let f = dir.join("a.txt"); fs::write(&f, b"hello 7z secret").unwrap();
    let z = dir.join("enc.7z");
    let opts = CreateOptions { password: "pw1234".into(), ..Default::default() };
    let r = create_with_options(&z, &[f], None, opts).unwrap();
    assert_eq!(r.files, 1);
    assert!(list(&z).is_err());
    assert_eq!(list_with_password(&z, "pw1234").unwrap().entries.len(), 1);
    assert!(list_with_password(&z, "wrong").is_err());
    let out = dir.join("out");
    extract_with_password(&z, None, &out, "pw1234").unwrap();
    assert_eq!(fs::read(out.join("a.txt")).unwrap(), b"hello 7z secret");
    assert!(extract_with_password(&z, None, &dir.join("out2"), "wrong").is_err());
    assert!(test_archive_with_password(&z, "pw1234").is_ok());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v38_parallel_extract_same_folder_no_tmp_collision() {
    // 같은 폴더에 작은 파일 수백 개를 병렬로 풀 때 임시 파일 이름이
    // 겹치면 rename이 No such file로 실패하던 경합 회귀 테스트.
    let dir = setup("v38-parallel");
    let many = dir.join("many");
    fs::create_dir_all(&many).unwrap();
    for i in 0..300 {
        fs::write(many.join(format!("f{i:03}.txt")), format!("내용 {i}").repeat(50)).unwrap();
    }
    let archive = dir.join("many.zip");
    create(&archive, &[many]).unwrap();
    for round in 0..5 {
        let dest = dir.join(format!("out{round}"));
        let r = extract(&archive, None, &dest).unwrap();
        assert_eq!(r.files, 300);
        for i in 0..300 {
            assert_eq!(
                fs::read_to_string(dest.join(format!("many/f{i:03}.txt"))).unwrap(),
                format!("내용 {i}").repeat(50),
                "round {round} f{i:03}"
            );
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn symlink_roundtrip_zip_and_tar() {
    let dir = std::env::temp_dir().join(format!("bufflozip-test-{}-symlink", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src/sub")).unwrap();
    fs::write(dir.join("src/real.txt"), "real").unwrap();
    std::os::unix::fs::symlink("real.txt", dir.join("src/link.txt")).unwrap();
    std::os::unix::fs::symlink("../real.txt", dir.join("src/sub/up.txt")).unwrap();
    std::os::unix::fs::symlink("/etc/passwd", dir.join("src/abs.txt")).unwrap();
    std::os::unix::fs::symlink("no-such-target", dir.join("src/broken.txt")).unwrap();
    for ext in ["zip", "tar", "tar.zst"] {
        let archive = dir.join(format!("out.{ext}"));
        let r = create(&archive, &[dir.join("src")]).unwrap();
        assert_eq!(r.files, 5, "{ext} 링크까지 센 파일 수");
        let dest = dir.join(format!("dest-{ext}"));
        let r = extract(&archive, None, &dest).unwrap();
        // 절대 링크는 만들지 않으므로 4개만 복원된다.
        assert_eq!(r.files, 4, "{ext} 복원 수");
        assert_eq!(fs::read_link(dest.join("src/link.txt")).unwrap(), Path::new("real.txt"));
        assert_eq!(fs::read_link(dest.join("src/sub/up.txt")).unwrap(), Path::new("../real.txt"));
        assert_eq!(fs::read_link(dest.join("src/broken.txt")).unwrap(), Path::new("no-such-target"));
        assert!(fs::symlink_metadata(dest.join("src/abs.txt")).is_err(), "{ext} 절대 링크 미생성");
        assert_eq!(fs::read_to_string(dest.join("src/real.txt")).unwrap(), "real");
    }
    let _ = fs::remove_dir_all(&dir);
}
