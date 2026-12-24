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
