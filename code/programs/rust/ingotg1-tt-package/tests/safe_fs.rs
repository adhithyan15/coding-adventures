//! Bounded reads, and writes that never go through an existing name.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use ingotg1_tt_package::safe_fs::{
    read_capped, read_capped_text, write_atomic, write_through, MAX_FILE_BYTES,
};

fn scratch(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("safe-{name}"));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_read_is_bounded_and_takes_regular_files_only() {
    let d = scratch("read");
    let f = d.join("f");
    fs::write(&f, "abc").unwrap();
    assert_eq!(read_capped(&f).unwrap(), b"abc");
    assert_eq!(read_capped_text(&f).unwrap(), "abc");
    fs::write(&f, [0xff]).unwrap();
    assert!(read_capped_text(&f).is_err());
    let file = fs::File::create(&f).unwrap();
    file.set_len(MAX_FILE_BYTES).unwrap();
    assert_eq!(read_capped(&f).unwrap().len() as u64, MAX_FILE_BYTES);
    file.set_len(MAX_FILE_BYTES + 1).unwrap();
    let e = read_capped(&f).unwrap_err().to_string();
    assert!(e.contains("larger than"), "{e}");
    let e = read_capped(&d).unwrap_err().to_string();
    assert!(e.contains("not a regular file"), "{e}");
    let e = read_capped(&d.join("missing")).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::NotFound);
}

#[cfg(unix)]
#[test]
fn a_link_is_neither_read_nor_written_through() {
    use std::os::unix::fs::symlink;
    let d = scratch("link");
    let victim = d.join("victim");
    fs::write(&victim, "keep").unwrap();
    let link = d.join("link");
    symlink(&victim, &link).unwrap();
    assert!(read_capped(&link).is_err());
    // A link already at the temporary name stops the write...
    let e = write_through(&link, &d.join("out"), b"new").unwrap_err();
    assert_eq!(e.kind(), ErrorKind::AlreadyExists);
    assert!(!d.join("out").exists());
    assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");
    // ...and a link at the destination is replaced, not followed.
    write_atomic(&link, b"new").unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_file());
    assert_eq!(fs::read_to_string(&link).unwrap(), "new");
    assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");
    assert_eq!(fs::read_dir(&d).unwrap().count(), 2, "no temporary left");
}

#[test]
fn a_failed_rename_is_an_error_and_the_leftover_is_visible() {
    let d = scratch("fail");
    fs::create_dir_all(d.join("dir/inner")).unwrap();
    assert!(write_atomic(&d.join("dir"), b"x").is_err());
    assert_eq!(fs::read_dir(&d).unwrap().count(), 2);
}
