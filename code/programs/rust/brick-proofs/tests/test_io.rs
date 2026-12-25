//! The only file access of the program: regular files only, capped, written through a temporary.

mod common;
use brick_proofs::io::*;
use common::*;
use std::path::Path;

#[test]
fn paths() {
    assert!(validate_path(Path::new("a/b")).is_ok());
    assert!(
        validate_path(Path::new("../a")).is_ok(),
        "the program's own layout uses .."
    );
    assert!(validate_path(Path::new("")).is_err());
    assert!(validate_path(Path::new(&"a".repeat(4097))).is_err());
    assert!(validate_path(Path::new("a\0b")).is_err());
    assert!(validate_user_path(Path::new("a/b")).is_ok());
    assert!(validate_user_path(Path::new("../a")).is_err());
    assert!(validate_user_path(Path::new("a/../b")).is_err());
    assert!(validate_user_path(Path::new("")).is_err());
    assert_eq!(show(Path::new("a\nb")), "a\\nb");
    assert_eq!(show(Path::new(&"a".repeat(500))).len(), 160);
}

#[test]
fn read_write_round_trip_and_replace() {
    let d = Scratch::new("io");
    let p = d.path().join("sub/dir/f.txt");
    write_file(&p, "one").unwrap(); // creates the directories
    assert_eq!(read_text(&p).unwrap(), "one");
    write_file(&p, "two").unwrap(); // replaces
    assert_eq!(read_file(&p).unwrap(), b"two");
    assert!(exists(&p));
    assert!(!exists(&d.path().join("nope")));
    // no temporary is left behind
    let names = list_files(p.parent().unwrap()).unwrap();
    assert_eq!(names, ["f.txt"]);
}

#[test]
fn refusals_are_clean() {
    let d = Scratch::new("io");
    // absent, a directory, not UTF-8, oversized
    assert!(read_file(&d.path().join("nope"))
        .unwrap_err()
        .contains("cannot stat"));
    assert!(read_file(d.path()).unwrap_err().contains("regular file"));
    let bin = d.path().join("bin");
    std::fs::write(&bin, [0xff, 0xfe]).unwrap();
    assert!(read_text(&bin).unwrap_err().contains("not UTF-8"));
    assert_eq!(read_file(&bin).unwrap(), [0xff, 0xfe]);
    let big = d.path().join("big");
    std::fs::write(&big, vec![b'x'; (MAX_FILE + 1) as usize]).unwrap();
    assert!(read_file(&big).unwrap_err().contains("larger than"));
    std::fs::write(&big, vec![b'x'; MAX_FILE as usize]).unwrap();
    assert_eq!(read_file(&big).unwrap().len() as u64, MAX_FILE);
    // a path that is not valid
    assert!(read_file(Path::new("")).is_err());
    assert!(write_file(Path::new(""), "x").is_err());
    // a target whose directory cannot be made (a parent is a file), and one that is a directory
    assert!(write_file(&bin.join("child"), "x")
        .unwrap_err()
        .contains("cannot create the directory"));
    let dir = d.path().join("adir");
    std::fs::create_dir(&dir).unwrap();
    assert!(write_file(&dir, "x").unwrap_err().contains("cannot move"));
    // listing: a missing directory, a file, and more than 4096 entries
    assert!(list_files(&d.path().join("nope"))
        .unwrap_err()
        .contains("cannot list"));
    assert!(list_files(&bin).is_err());
    let many = d.path().join("many");
    std::fs::create_dir(&many).unwrap();
    for i in 0..4097 {
        std::fs::write(many.join(format!("f{i}")), "").unwrap();
    }
    assert!(list_files(&many).unwrap_err().contains("more than 4096"));
}

#[test]
fn listing_sorts_and_refuses_a_directory_entry() {
    let d = Scratch::new("io");
    std::fs::write(d.path().join("b"), "").unwrap();
    std::fs::write(d.path().join("a"), "").unwrap();
    assert_eq!(list_files(d.path()).unwrap(), ["a", "b"]);
    // the module documentation says a stray entry is refused, not skipped
    std::fs::create_dir(d.path().join("sub")).unwrap();
    let e = list_files(d.path()).unwrap_err();
    assert!(e.contains("not a regular file") && e.contains("sub"), "{e}");
    // list_dirs is the other half: only the entries that are not regular files
    assert_eq!(list_dirs(d.path()).unwrap(), ["sub"]);
    assert!(list_dirs(&d.path().join("nope")).is_err());
}

#[cfg(unix)]
#[test]
fn a_symlink_is_never_followed_for_reading_and_is_replaced_for_writing() {
    use std::os::unix::fs::symlink;
    let d = Scratch::new("io");
    let target = d.path().join("target");
    std::fs::write(&target, "secret").unwrap();
    let link = d.path().join("link");
    symlink(&target, &link).unwrap();
    assert!(read_file(&link).unwrap_err().contains("regular file"));
    assert!(exists(&link));
    // a dangling link exists, and is refused rather than treated as absent
    let dangling = d.path().join("dangling");
    symlink(d.path().join("gone"), &dangling).unwrap();
    assert!(exists(&dangling));
    assert!(read_file(&dangling).is_err());
    // writing replaces the link and does not write through it
    write_file(&link, "new").unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "secret");
    assert_eq!(read_text(&link).unwrap(), "new");
    // a symlink in a listed directory is refused, not skipped
    symlink(&target, d.path().join("l2")).unwrap();
    assert!(list_files(d.path())
        .unwrap_err()
        .contains("not a regular file"));
    assert!(list_dirs(d.path()).unwrap().contains(&"l2".to_string()));
}
