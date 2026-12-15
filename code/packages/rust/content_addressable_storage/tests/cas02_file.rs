//! FileBackend tests: layout, no-replace publication, typed refusals.
//!
//! Symlink refusal has directory-at-path twins that run everywhere, so the
//! refusal lines stay covered on Windows CI where link creation needs
//! privileges (the symlink variants are Unix-only).

#[path = "common/mod.rs"]
mod common;

use coding_adventures_content_addressable_storage::cas02::{
    Digest, FileBackend, HashAlgorithm, ObjectBackend, VerifiedCas,
};
use common::{fnv32, TempRoot};

fn test32() -> HashAlgorithm {
    HashAlgorithm::new("test32", 4, fnv32).unwrap()
}

fn address(bytes: &[u8]) -> Digest {
    test32().digest(bytes).unwrap()
}

fn file_backend(root: &TempRoot) -> FileBackend {
    FileBackend::new(root.path(), 1 << 20).unwrap()
}

#[test]
fn put_and_get_round_trip_with_identical_addresses() {
    let root = TempRoot::new("roundtrip");
    let backend = file_backend(&root);
    let cas = VerifiedCas::new(backend, test32());
    let address = cas.put(b"abc").unwrap();
    assert_eq!(address, test32().digest(b"abc").unwrap());
    assert_eq!(cas.get(&address).unwrap(), b"abc");
    assert_eq!(cas.put(b"abc").unwrap(), address);
}

#[test]
fn objects_live_at_root_algorithm_hex_with_exact_bytes() {
    let root = TempRoot::new("layout");
    let address = VerifiedCas::new(file_backend(&root), test32())
        .put(b"zz")
        .unwrap();
    let path = root.path().join("test32").join(address.hex());
    assert_eq!(std::fs::read(path).unwrap(), b"zz");
}

#[test]
fn insertion_never_replaces() {
    let root = TempRoot::new("noreplace");
    let backend = file_backend(&root);
    let at = address(b"x");
    assert_eq!(backend.put_if_absent(&at, b"x").unwrap(), b"x");
    assert_eq!(backend.put_if_absent(&at, b"x").unwrap(), b"x");
}

#[test]
fn corrupt_existing_bytes_refuse_on_put_and_get() {
    let root = TempRoot::new("corrupt");
    let at = address(b"one");
    file_backend(&root).put_if_absent(&at, b"one").unwrap();
    std::fs::write(root.path().join("test32").join(at.hex()), b"junk").unwrap();
    let cas = VerifiedCas::new(file_backend(&root), test32());
    assert!(cas.get(&at).is_err());
    assert!(cas.put(b"one").is_err());
}

#[test]
fn missing_reads_are_none_and_facade_reports_missing() {
    let root = TempRoot::new("missing");
    let backend = file_backend(&root);
    let at = address(b"gone");
    assert_eq!(backend.read(&at).unwrap(), None);
    let cas = VerifiedCas::new(file_backend(&root), test32());
    assert!(cas.get(&at).is_err());
}

#[test]
fn size_bound_refuses_on_put_and_on_read() {
    let root = TempRoot::new("bound");
    let at = address(b"abcde");
    let tight = FileBackend::new(root.path(), 4).unwrap();
    assert!(tight.put_if_absent(&at, b"abcde").is_err());
    file_backend(&root).put_if_absent(&at, b"abcde").unwrap();
    assert!(tight.read(&at).is_err());
}

#[test]
fn empty_objects_round_trip() {
    let root = TempRoot::new("empty");
    let at = address(b"");
    file_backend(&root).put_if_absent(&at, b"").unwrap();
    assert_eq!(file_backend(&root).read(&at).unwrap(), Some(b"".to_vec()));
}

#[test]
fn multi_chunk_objects_round_trip_past_the_read_window() {
    let root = TempRoot::new("chunks");
    let big = vec![7u8; 70_000];
    let at = address(&big);
    file_backend(&root).put_if_absent(&at, &big).unwrap();
    assert_eq!(file_backend(&root).read(&at).unwrap(), Some(big));
}

#[test]
fn reads_crossing_the_bound_report_witnessed_size() {
    use coding_adventures_content_addressable_storage::cas02::ReadError;

    let root = TempRoot::new("witness");
    let at = address(b"123456");
    file_backend(&root).put_if_absent(&at, b"123456").unwrap();
    match file_backend(&root).read(&at) {
        Err(ReadError::TooLarge(e)) if e.limit == 1 << 20 => {
            panic!("roomy backend must not refuse: {e:?}")
        }
        _ => {}
    }
    let tight = FileBackend::new(root.path(), 4).unwrap();
    match tight.read(&at) {
        Err(ReadError::TooLarge(e)) => {
            assert_eq!((e.size, e.limit), (5, 4));
        }
        other => panic!("expected TooLarge, got {other:?}"),
    }
}

#[test]
fn directory_at_object_path_refuses() {
    let root = TempRoot::new("dirleaf");
    let at = address(b"x");
    let dir = root.path().join("test32");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir(dir.join(at.hex())).unwrap();
    assert!(file_backend(&root).read(&at).is_err());
}

#[cfg(not(windows))]
#[test]
fn symlink_at_object_path_refuses() {
    let root = TempRoot::new("symleaf");
    let at = address(b"x");
    let dir = root.path().join("test32");
    std::fs::create_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink(root.path(), dir.join(at.hex())).unwrap();
    assert!(file_backend(&root).read(&at).is_err());
}

#[test]
fn non_directory_namespace_refuses() {
    let root = TempRoot::new("nsfile");
    std::fs::write(root.path().join("test32"), b"blocker").unwrap();
    assert!(file_backend(&root)
        .put_if_absent(&address(b"x"), b"x")
        .is_err());
}

#[cfg(not(windows))]
#[test]
fn symlink_namespace_refuses() {
    let root = TempRoot::new("nslink");
    std::os::unix::fs::symlink(root.path(), root.path().join("test32")).unwrap();
    assert!(file_backend(&root)
        .put_if_absent(&address(b"x"), b"x")
        .is_err());
}

#[test]
fn missing_or_file_root_refuses_at_bind() {
    assert!(FileBackend::new(&TempRoot::new("ghost").path().join("nope"), 8).is_err());
    let root = TempRoot::new("fileroot");
    let file = root.path().join("f");
    std::fs::write(&file, b"x").unwrap();
    assert!(FileBackend::new(&file, 8).is_err());
}

#[test]
fn replaced_root_refuses_on_next_operation() {
    let root = TempRoot::new("replroot");
    let backend = file_backend(&root);
    std::fs::remove_dir_all(root.path()).unwrap();
    assert!(backend.read(&address(b"x")).is_err());
}

#[test]
fn invalid_bound_refuses_at_bind() {
    let root = TempRoot::new("badbound");
    assert!(FileBackend::new(root.path(), 0).is_err());
}

#[test]
fn close_then_use_refuses() {
    let root = TempRoot::new("close");
    let backend = file_backend(&root);
    assert!(!backend.is_closed());
    backend.close();
    backend.close();
    assert!(backend.is_closed());
    assert!(backend.read(&address(b"x")).is_err());
    assert!(backend.put_if_absent(&address(b"x"), b"x").is_err());
}

#[test]
fn temporary_name_collision_retries_to_the_next_counter() {
    let root = TempRoot::new("collide");
    let dir = root.path().join("test32");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(".pending-1"), b"squat").unwrap();
    let at = address(b"y");
    assert_eq!(file_backend(&root).put_if_absent(&at, b"y").unwrap(), b"y");
    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with(".pending-"))
        .collect();
    assert_eq!(leftovers.len(), 1);
}

#[test]
fn exhausted_staging_fails_typed() {
    let root = TempRoot::new("exhaust");
    let dir = root.path().join("test32");
    std::fs::create_dir_all(&dir).unwrap();
    for i in 1..=64 {
        std::fs::write(dir.join(format!(".pending-{i}")), b"squat").unwrap();
    }
    assert!(file_backend(&root)
        .put_if_absent(&address(b"z"), b"z")
        .is_err());
}

#[test]
fn no_temporaries_survive_a_clean_put() {
    let root = TempRoot::new("clean");
    file_backend(&root)
        .put_if_absent(&address(b"q"), b"q")
        .unwrap();
    let leftovers: Vec<_> = std::fs::read_dir(root.path().join("test32"))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with(".pending-"))
        .collect();
    assert!(leftovers.is_empty());
}
