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
        let opts = CreateOptions { split_bytes: 100_000, level, skip_compressed: true };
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
    let opts = CreateOptions { split_bytes: 0, level: 1, skip_compressed: true };
    let r = create_with_options(&archive, &inputs, None, opts).unwrap();
    assert!(r.dest.ends_with("single.tar.zst"));
    let dest = dir.join("out-single");
    extract(&archive, None, &dest).unwrap();
    assert_eq!(fs::read(dest.join("movie.mp4")).unwrap(), rnd);

    // 잘못된 수준/형식은 오류
    assert!(create_with_options(&dir.join("x.tar.zst"), &inputs, None,
        CreateOptions { split_bytes: 0, level: 5, skip_compressed: false }).is_err());
    assert!(create_with_options(&dir.join("x.zip"), &inputs, None,
        CreateOptions { split_bytes: 100_000, level: 3, skip_compressed: false }).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn tarzst_options_long_name() {
    let dir = setup("zst-long");
    let long_dir = dir.join("a".repeat(60)).join("b".repeat(60));
    fs::create_dir_all(&long_dir).unwrap();
    fs::write(long_dir.join("deep.txt"), "긴 경로 파일").unwrap();
    let archive = dir.join("long.tar.zst");
    let opts = CreateOptions { split_bytes: 50_000, level: 3, skip_compressed: true };
    create_with_options(&archive, &[dir.join("a".repeat(60))], None, opts).unwrap();
    let dest = dir.join("out");
    extract(&split_part_path(&archive, 1), None, &dest).unwrap();
    let found = dest.join("a".repeat(60)).join("b".repeat(60)).join("deep.txt");
    assert_eq!(fs::read_to_string(found).unwrap(), "긴 경로 파일");
    let _ = fs::remove_dir_all(&dir);
}
