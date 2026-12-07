//! Hostile names and paths: `..`, separators, absolute paths, symlinks, shell
//! metacharacters.  Nothing may escape the data directory; every case is a clean `Err`.

mod common;
use common::{committed, data_dir};
use ingot4_golden::{find, validate_file_name, DirStore, GoldenError, MemStore, Store};
use std::path::PathBuf;

const BAD_NAMES: [&str; 14] = [
    "",
    ".",
    "..",
    "../G1.hex",
    "..\\G1.hex",
    "a/../b",
    "/etc/passwd",
    "C:\\Windows\\win.ini",
    "G1/../../x",
    ".hidden",
    "G1.hex; rm -rf /",
    "G1.hex\0",
    "G1 .hex",
    "G1..hex",
];

#[test]
fn hostile_file_names_are_refused_everywhere() {
    for n in BAD_NAMES {
        assert!(
            matches!(validate_file_name(n), Err(GoldenError::BadName(_))),
            "{n:?}"
        );
        let mut mem = MemStore::default();
        assert!(mem.write(n, b"x").is_err(), "mem write {n:?}");
        assert!(mem.read(n).is_err(), "mem read {n:?}");
        let mut disk = DirStore::new(data_dir()).unwrap();
        assert!(disk.write(n, b"x").is_err(), "disk write {n:?}");
        assert!(disk.read(n).is_err(), "disk read {n:?}");
    }
    // over-long names
    assert!(validate_file_name(&"a".repeat(65)).is_err());
    assert!(validate_file_name(&"a".repeat(64)).is_ok());
}

#[test]
fn hostile_program_names_do_not_resolve_to_corpus_entries() {
    for n in [
        "../G1", "G1/", "g1", "G1 ", "G1\0", "", "G9", "..", "G1.nib",
    ] {
        assert!(find(n).is_none(), "{n:?}");
    }
    assert!(find("G1").is_some());
}

#[test]
fn hostile_directory_arguments_with_dotdot_are_refused() {
    let base = data_dir();
    for d in [
        base.join(".."),
        base.join("../golden"),
        PathBuf::from(".."),
        PathBuf::from("a/../b"),
    ] {
        assert!(
            matches!(DirStore::new(d.clone()), Err(GoldenError::BadDir(_))),
            "{d:?}"
        );
    }
    // not a directory
    assert!(matches!(
        DirStore::new(base.join("G1.nib")),
        Err(GoldenError::BadDir(_))
    ));
    assert!(matches!(
        DirStore::new(base.join("does-not-exist")),
        Err(GoldenError::BadDir(_))
    ));
}

#[test]
fn a_read_of_a_file_that_does_not_exist_is_none_not_an_error() {
    let s = DirStore::new(data_dir()).unwrap();
    assert_eq!(s.read("nothing_here.hex").unwrap(), None);
}

/// A scratch directory under the system temp dir, removed on drop.
struct Scratch(PathBuf);
impl Scratch {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("ingot4-golden-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Scratch(p)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
#[test]
fn hostile_symlinks_are_refused_for_read_and_write_and_the_target_is_untouched() {
    let outside = Scratch::new("outside");
    let inside = Scratch::new("inside");
    let secret = outside.0.join("secret.txt");
    std::fs::write(&secret, b"do not touch").unwrap();
    std::os::unix::fs::symlink(&secret, inside.0.join("G1.hex")).unwrap();
    let mut s = DirStore::new(inside.0.clone()).unwrap();
    assert!(matches!(s.read("G1.hex"), Err(GoldenError::BadName(_))));
    assert!(matches!(
        s.write("G1.hex", b"overwritten"),
        Err(GoldenError::BadName(_))
    ));
    assert_eq!(std::fs::read(&secret).unwrap(), b"do not touch");
}

#[test]
fn hostile_oversized_file_on_disk_is_refused_before_reading() {
    let d = Scratch::new("big");
    std::fs::write(d.0.join("G1.hex"), vec![b'x'; 70_000]).unwrap();
    let s = DirStore::new(d.0.clone()).unwrap();
    assert!(matches!(
        s.read("G1.hex"),
        Err(GoldenError::TooLarge { .. })
    ));
}

#[test]
fn write_then_read_roundtrips_inside_the_directory_only() {
    let d = Scratch::new("rt");
    let mut s = DirStore::new(d.0.clone()).unwrap();
    s.write("X1.hex", b"abc").unwrap();
    assert_eq!(s.read("X1.hex").unwrap().unwrap(), b"abc");
    let names: Vec<_> = std::fs::read_dir(&d.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["X1.hex"]);
    // writing into a directory that has been removed surfaces an Io error
    drop(d);
    assert!(matches!(
        s.write("X1.hex", b"x"),
        Err(GoldenError::Io { .. })
    ));
}

#[test]
fn error_messages_are_printable_for_every_variant() {
    let all = [
        GoldenError::BadName("n".into()),
        GoldenError::BadDir("d".into()),
        GoldenError::Io {
            file: "f".into(),
            message: "m".into(),
        },
        GoldenError::TooLarge {
            file: "f".into(),
            len: 1,
        },
        GoldenError::Missing("f".into()),
        GoldenError::NotUtf8("f".into()),
        GoldenError::Compile {
            name: "n".into(),
            message: "m".into(),
        },
        GoldenError::BadImage {
            name: "n".into(),
            len: 0,
        },
        GoldenError::Lockstep {
            name: "n".into(),
            error: cpu_lockstep::LockstepError::EmptyProgram,
        },
        GoldenError::NotHalted {
            name: "n".into(),
            steps: 1,
        },
        GoldenError::StateMismatch {
            name: "n".into(),
            detail: "d".into(),
        },
        GoldenError::Drift {
            file: "f".into(),
            detail: "d".into(),
        },
        GoldenError::Usage("u".into()),
    ];
    for e in &all {
        assert!(!e.to_string().is_empty());
    }
    let boxed: Box<dyn std::error::Error> = Box::new(all[0].clone());
    assert!(boxed.to_string().contains("refused"));
    let _ = committed();
}
