//! Hostile names and paths: `..`, separators, absolute paths, symlinks, shell
//! metacharacters.  Nothing may escape the data directory; every case is a clean `Err`.

mod common;
use common::{committed, data_dir};
use ingot4_golden::store::open_for_read;
use ingot4_golden::{
    find, generate, validate_file_name, DirStore, GoldenError, MemStore, Store, MAX_FILE_BYTES,
};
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
fn hostile_oversized_file_on_disk_is_refused() {
    let d = Scratch::new("big");
    std::fs::write(d.0.join("G1.hex"), vec![b'x'; 70_000]).unwrap();
    let s = DirStore::new(d.0.clone()).unwrap();
    assert!(matches!(
        s.read("G1.hex"),
        Err(GoldenError::TooLarge { .. })
    ));
}

/// The cap is enforced by *reading*, not by trusting `metadata().len()`: a
/// 100 MB sparse file is refused, and `len` shows only cap + 1 bytes were read.
#[test]
fn a_file_larger_than_the_cap_is_refused_after_at_most_cap_plus_one_bytes() {
    let d = Scratch::new("sparse");
    let f = std::fs::File::create(d.0.join("G1.hex")).unwrap();
    f.set_len(100_000_000).unwrap();
    let s = DirStore::new(d.0.clone()).unwrap();
    assert_eq!(
        s.read("G1.hex").unwrap_err(),
        GoldenError::TooLarge {
            file: "G1.hex".into(),
            len: MAX_FILE_BYTES + 1
        }
    );
    // Exactly at the cap is fine.
    std::fs::write(d.0.join("G2.hex"), vec![b'y'; MAX_FILE_BYTES]).unwrap();
    assert_eq!(s.read("G2.hex").unwrap().unwrap().len(), MAX_FILE_BYTES);
}

/// A directory named like a corpus file is refused, not read.
#[test]
fn a_directory_named_like_a_corpus_file_is_refused_on_read() {
    let d = Scratch::new("dirread");
    std::fs::create_dir(d.0.join("G1.hex")).unwrap();
    let s = DirStore::new(d.0.clone()).unwrap();
    assert!(matches!(s.read("G1.hex"), Err(GoldenError::BadName(_))));
}

/// Run `mkfifo`; `None` (with a printed note) if it is not available.
#[cfg(target_os = "linux")]
fn make_fifo(path: &std::path::Path) -> Option<()> {
    match std::process::Command::new("mkfifo").arg(path).status() {
        Ok(s) if s.success() => Some(()),
        other => {
            eprintln!("SKIPPED: mkfifo unavailable or failed ({other:?})");
            None
        }
    }
}

/// A FIFO named like a corpus file must be refused promptly, not hang the read
/// waiting for a writer (a hang would also bypass the size cap).
#[cfg(target_os = "linux")]
#[test]
fn a_fifo_named_like_a_corpus_file_is_refused_not_hung() {
    let d = Scratch::new("fifo");
    if make_fifo(&d.0.join("G1.hex")).is_none() {
        return;
    }
    let s = DirStore::new(d.0.clone()).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(s.read("G1.hex"));
    });
    let r = rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("read of a FIFO hung");
    assert!(matches!(r, Err(GoldenError::BadName(_))), "{r:?}");
}

/// Write a copy of the committed sources into `dir`.
fn plant_sources(dir: &std::path::Path) {
    let mut s = DirStore::new(dir.to_path_buf()).unwrap();
    for (name, bytes) in common::sources_only().files {
        s.write(&name, &bytes).unwrap();
    }
}

fn leftovers(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with('.'))
        .collect()
}

/// A hard link planted at a target shares its inode with a file outside the data
/// directory.  Writing *through* it would change that file; `gen` must instead
/// replace the directory entry and leave the outside file alone.
#[cfg(unix)]
#[test]
fn gen_does_not_write_through_a_hard_link_to_an_outside_file() {
    use std::os::unix::fs::MetadataExt;
    let outside = Scratch::new("hl-outside");
    let inside = Scratch::new("hl-inside");
    plant_sources(&inside.0);
    let victim = outside.0.join("precious.txt");
    std::fs::write(&victim, b"do not touch").unwrap();
    // G1.expect.json is a generated file (a Nib `.hex` is an input and is never written).
    std::fs::hard_link(&victim, inside.0.join("G1.expect.json")).unwrap();
    assert_eq!(std::fs::metadata(&victim).unwrap().nlink(), 2);

    let mut s = DirStore::new(inside.0.clone()).unwrap();
    generate(&mut s).unwrap();

    assert_eq!(std::fs::read(&victim).unwrap(), b"do not touch");
    assert_eq!(
        std::fs::metadata(&victim).unwrap().nlink(),
        1,
        "link replaced"
    );
    let fresh = std::fs::read_to_string(inside.0.join("G1.expect.json")).unwrap();
    assert!(
        fresh.starts_with('{'),
        "G1.expect.json now holds the generated JSON"
    );
    assert!(leftovers(&inside.0).is_empty());
}

/// `gen` replaces a planted symlink (it does not follow it) and an outside
/// target stays unchanged.
#[cfg(unix)]
#[test]
fn gen_replaces_a_planted_symlink_without_following_it() {
    let outside = Scratch::new("sl-outside");
    let inside = Scratch::new("sl-inside");
    plant_sources(&inside.0);
    let victim = outside.0.join("precious.txt");
    std::fs::write(&victim, b"do not touch").unwrap();
    std::os::unix::fs::symlink(&victim, inside.0.join("G2.expect.json")).unwrap();
    let mut s = DirStore::new(inside.0.clone()).unwrap();
    generate(&mut s).unwrap();
    assert_eq!(std::fs::read(&victim).unwrap(), b"do not touch");
    let meta = std::fs::symlink_metadata(inside.0.join("G2.expect.json")).unwrap();
    assert!(meta.is_file(), "the symlink entry was replaced by a file");
}

/// `gen` replaces a FIFO planted at a target instead of opening (and hanging on) it.
#[cfg(target_os = "linux")]
#[test]
fn gen_replaces_a_planted_fifo() {
    let inside = Scratch::new("fifo-gen");
    plant_sources(&inside.0);
    if make_fifo(&inside.0.join("G3.expect.json")).is_none() {
        return;
    }
    let mut s = DirStore::new(inside.0.clone()).unwrap();
    generate(&mut s).unwrap();
    assert!(std::fs::symlink_metadata(inside.0.join("G3.expect.json"))
        .unwrap()
        .is_file());
}

/// A rename that fails part-way: the set is *not* atomic.  Earlier targets keep
/// their new content, later ones their old content, and every temporary is
/// removed.  OBSERVED, so a change to it is a visible decision.
#[cfg(unix)]
#[test]
fn observed_a_failed_rename_leaves_earlier_targets_new_and_removes_all_temporaries() {
    let d = Scratch::new("partial");
    plant_sources(&d.0);
    std::fs::write(d.0.join("G1.expect.json"), b"old2").unwrap();
    // U1.hex (the one generated .hex, written after every G*.expect.json) is a non-empty
    // directory: rename(file, dir) fails.
    std::fs::create_dir(d.0.join("U1.hex")).unwrap();
    std::fs::write(d.0.join("U1.hex").join("x"), b"x").unwrap();
    std::fs::write(d.0.join("U1.expect.json"), b"old4").unwrap();
    let input = std::fs::read(d.0.join("G1.hex")).unwrap();
    let mut s = DirStore::new(d.0.clone()).unwrap();
    let e = generate(&mut s).unwrap_err();
    assert!(
        matches!(&e, GoldenError::Io { file, .. } if file == "U1.hex"),
        "{e:?}"
    );
    assert_ne!(std::fs::read(d.0.join("G1.expect.json")).unwrap(), b"old2");
    assert_eq!(std::fs::read(d.0.join("U1.expect.json")).unwrap(), b"old4");
    assert_eq!(
        std::fs::read(d.0.join("G1.hex")).unwrap(),
        input,
        "inputs untouched"
    );
    assert!(leftovers(&d.0).is_empty(), "{:?}", leftovers(&d.0));
}

/// A failure while *staging* (here: every temporary name for the second output
/// is taken) touches no target, and the first output's temporary is removed.
#[test]
fn a_staging_failure_touches_no_target_and_cleans_up() {
    let d = Scratch::new("stage-fail");
    let pid = std::process::id();
    for attempt in 0..8 {
        std::fs::write(
            d.0.join(format!(".ingot4-gen-{pid}-1-{attempt}.tmp")),
            b"stale",
        )
        .unwrap();
    }
    let mut s = DirStore::new(d.0.clone()).unwrap();
    let files = vec![
        ("A1.hex".to_string(), b"a".to_vec()),
        ("A2.hex".to_string(), b"b".to_vec()),
    ];
    let e = s.write_all(&files).unwrap_err();
    assert!(
        matches!(&e, GoldenError::Io { file, message } if file == "A2.hex" && message.contains("no free temporary name")),
        "{e:?}"
    );
    assert!(!d.0.join("A1.hex").exists() && !d.0.join("A2.hex").exists());
    // Only the 8 stale files we planted remain; the first output's temporary is gone.
    assert_eq!(leftovers(&d.0).len(), 8);
}

/// A stale temporary from a crashed run does not block `gen`: the next free
/// attempt name is used.
#[test]
fn a_stale_temporary_name_is_skipped() {
    let d = Scratch::new("stale");
    let pid = std::process::id();
    std::fs::write(d.0.join(format!(".ingot4-gen-{pid}-0-0.tmp")), b"stale").unwrap();
    let mut s = DirStore::new(d.0.clone()).unwrap();
    s.write_all(&[("A1.hex".to_string(), b"a".to_vec())])
        .unwrap();
    assert_eq!(std::fs::read(d.0.join("A1.hex")).unwrap(), b"a");
    assert_eq!(leftovers(&d.0), [format!(".ingot4-gen-{pid}-0-0.tmp")]);
}

/// A bad name anywhere in the batch is refused before any file is created.
#[test]
fn write_all_validates_every_name_before_creating_anything() {
    let d = Scratch::new("batch-names");
    let mut s = DirStore::new(d.0.clone()).unwrap();
    let files = vec![
        ("A1.hex".to_string(), b"a".to_vec()),
        ("../evil".to_string(), b"b".to_vec()),
    ];
    assert!(matches!(s.write_all(&files), Err(GoldenError::BadName(_))));
    assert_eq!(std::fs::read_dir(&d.0).unwrap().count(), 0);
    let mut m = MemStore::default();
    assert!(matches!(m.write_all(&files), Err(GoldenError::BadName(_))));
    assert!(m.files.is_empty(), "MemStore is all-or-nothing too");
    m.write_all(&files[..1]).unwrap();
    assert_eq!(m.files["A1.hex"], b"a");
}

/// A successful `gen` into a real directory leaves no temporaries behind.
#[test]
fn a_successful_gen_leaves_no_temporaries() {
    let d = Scratch::new("clean");
    plant_sources(&d.0);
    let mut s = DirStore::new(d.0.clone()).unwrap();
    assert_eq!(generate(&mut s).unwrap().len(), 10);
    assert!(leftovers(&d.0).is_empty());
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
        GoldenError::BadHex {
            file: "f".into(),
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

/// A path that cannot even be inspected (the data directory was replaced by a
/// regular file, so every name under it is `ENOTDIR`) is an `Io` error, not `None`.
#[test]
fn a_read_under_a_directory_that_became_a_file_is_an_io_error() {
    let d = Scratch::new("enotdir");
    let s = DirStore::new(d.0.clone()).unwrap();
    std::fs::remove_dir(&d.0).unwrap();
    std::fs::write(&d.0, b"now a file").unwrap();
    let r = s.read("G1.hex");
    std::fs::remove_file(&d.0).unwrap();
    assert!(matches!(r, Err(GoldenError::Io { .. })), "{r:?}");
    std::fs::create_dir(&d.0).unwrap(); // let Scratch clean up
}

/// A data directory that vanished is an `Io` error, not "every fixture is
/// absent".  This is the path Windows takes for the test above as well, because
/// it reports a name under a regular file as "not found", not ENOTDIR.
#[test]
fn a_read_after_the_data_directory_vanished_is_an_io_error() {
    let d = Scratch::new("vanished");
    let s = DirStore::new(d.0.clone()).unwrap();
    std::fs::remove_dir(&d.0).unwrap();
    let r = s.read("G1.hex");
    std::fs::create_dir(&d.0).unwrap(); // let Scratch clean up
    assert!(matches!(r, Err(GoldenError::Io { .. })), "{r:?}");
    // With the directory back, a missing fixture is plain absence again.
    assert!(matches!(s.read("G1.hex"), Ok(None)));
}

/// Where the open flags are known (`O_NOFOLLOW`), the `open` itself refuses a
/// symlink, with no help from the `symlink_metadata` pre-check: this is what closes
/// the window between that check and the open.
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
#[test]
fn the_open_itself_refuses_to_follow_a_symlink() {
    let d = Scratch::new("nofollow");
    std::fs::write(d.0.join("real"), b"data").unwrap();
    std::os::unix::fs::symlink(d.0.join("real"), d.0.join("link")).unwrap();
    assert!(open_for_read(&d.0.join("real")).is_ok());
    let e = open_for_read(&d.0.join("link")).unwrap_err();
    assert_ne!(e.kind(), std::io::ErrorKind::NotFound, "{e}");
}

#[test]
fn open_for_read_reports_a_missing_file_as_an_error() {
    let d = Scratch::new("openmissing");
    assert!(open_for_read(&d.0.join("nothing")).is_err());
}
