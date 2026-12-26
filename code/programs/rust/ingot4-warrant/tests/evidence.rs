//! The committed receipt, and what it may say.

use hw_proof::labels::forbidden_word_in;
use hw_proof::Limits;
use ingot4_warrant::cli::{parse, read, receipt_path, run_in, utf8, write, MAX_RECEIPT, RECEIPT};
use ingot4_warrant::doc::{edit, SOURCE};
use ingot4_warrant::miter::classes;
use ingot4_warrant::receipt::{committed, control, render, Sabotage, SABOTAGE};
use ingot4_warrant::{Error, THIRD_PARTY_LINKED, THIRD_PARTY_LOCKED_ONLY};
use std::path::PathBuf;

const COMMITTED: &str = include_str!("../receipts/isa-equiv.txt");

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

#[test]
fn the_committed_receipt_is_what_this_build_produces() {
    let now = committed().expect("every row is checked and every control fires");
    assert_eq!(now, COMMITTED);
    let rows: Vec<&str> = now.lines().filter(|l| l.starts_with("row ")).collect();
    assert_eq!(rows.len(), classes().len());
    assert!(rows.iter().all(|r| r.contains(" rung=checked ")));
    let controls = now.lines().filter(|l| l.starts_with("control ")).count();
    assert_eq!(controls, SABOTAGE.len());
    assert_eq!(forbidden_word_in(&now), None);
}

#[test]
fn a_wrong_document_is_refuted_with_a_replayed_case_and_gets_no_receipt() {
    let s = &SABOTAGE[0];
    let mutant = edit(SOURCE, s.find, s.replace).unwrap();
    let e = render(&mutant, &[], &Limits::ROUTE).unwrap_err();
    assert!(matches!(e, Error::Refuted(_)), "{e}");
    assert!(e.to_string().contains("acc"), "{e}");
}

#[test]
fn a_control_that_changes_nothing_fails_the_run() {
    let harmless = Sabotage {
        name: "harmless",
        find: "halted or is_hlt(b1)",
        replace: "is_hlt(b1) or halted",
    };
    let e = control(SOURCE, &harmless, &Limits::ROUTE).unwrap_err();
    assert!(e.to_string().contains("was not seen"), "{e}");
    let missing = Sabotage {
        name: "missing",
        find: "no such text",
        replace: "",
    };
    assert!(control(SOURCE, &missing, &Limits::ROUTE).is_err());
}

#[test]
fn an_exhausted_conflict_budget_is_no_verdict() {
    let limits = Limits {
        max_conflicts: 0,
        ..Limits::ROUTE
    };
    let e = render(SOURCE, &[], &limits).unwrap_err();
    assert!(matches!(e, Error::Solve(_)), "{e}");
    // A proof that costs more checker work than allowed is no pass either.
    let limits = Limits {
        max_check_work: 0,
        ..Limits::ROUTE
    };
    let e = render(SOURCE, &[], &limits).unwrap_err();
    assert!(e.to_string().contains("checker work"), "{e}");
}

#[test]
fn the_command_line_is_a_verb_and_nothing_else() {
    assert!(parse(&args(&["gen"])).unwrap());
    assert!(!parse(&args(&["check"])).unwrap());
    for bad in [
        &[][..],
        &["prove"],
        &["gen", "--receipt", "x"],
        &["check", "x"],
    ] {
        assert!(parse(&args(bad)).is_err(), "{bad:?}");
    }
    let ok = utf8([std::ffi::OsString::from("gen")].into_iter()).unwrap();
    assert_eq!(ok, ["gen"]);
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        let bad = std::ffi::OsString::from_vec(vec![0xff]);
        let e = utf8([bad].into_iter()).unwrap_err();
        assert!(e.to_string().contains("usage"), "{e}");
    }
}

/// A directory nobody else can have made: `create_dir` fails if it exists.
fn fresh_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("{tag}-{}-{nanos}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    dir
}

#[test]
fn gen_then_check_round_trips_and_any_changed_byte_is_refused() {
    let dir = fresh_dir("receipt");
    // No receipts/ directory yet: nothing is created for the caller.
    assert!(run_in(&dir, &args(&["gen"]), &mut Vec::new()).is_err());
    std::fs::create_dir(dir.join("receipts")).unwrap();
    let path = dir.join(RECEIPT);
    assert_eq!(receipt_path(&dir).unwrap(), path);
    let mut out = Vec::new();
    run_in(&dir, &args(&["gen"]), &mut out).unwrap();
    assert_eq!(out, COMMITTED.as_bytes());
    run_in(&dir, &args(&["check"]), &mut Vec::new()).unwrap();
    write(&path, &COMMITTED.replacen("checked", "Checked", 1)).unwrap();
    let e = run_in(&dir, &args(&["check"]), &mut Vec::new()).unwrap_err();
    assert!(matches!(e, Error::Refuted(_)), "{e}");

    // Not a regular file, too large (the cap itself is accepted), or absent.
    assert!(read(&dir).is_err());
    write(&path, &"x".repeat(MAX_RECEIPT as usize)).unwrap();
    assert_eq!(read(&path).unwrap().len() as u64, MAX_RECEIPT);
    write(&path, &"x".repeat(MAX_RECEIPT as usize + 1)).unwrap();
    assert!(read(&path).is_err());
    assert!(read(&dir.join("absent")).is_err());
    assert!(write(&dir.join("no/such/dir"), "x").is_err());
    // A rename onto a directory fails, and the temporary is removed.
    std::fs::create_dir_all(dir.join("taken/inner")).unwrap();
    assert!(write(&dir.join("taken"), "x").is_err());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);

    // A closed output is an error, not a silent success.
    struct Closed;
    impl std::io::Write for Closed {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    assert!(run_in(&dir, &args(&["gen"]), &mut Closed).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_symlink_is_neither_read_nor_followed_as_the_receipts_directory() {
    use std::os::unix::fs::symlink;
    let dir = fresh_dir("link");
    std::fs::write(dir.join("real"), "x").unwrap();
    symlink(dir.join("real"), dir.join("link")).unwrap();
    assert!(read(&dir.join("link")).is_err());
    std::fs::create_dir(dir.join("elsewhere")).unwrap();
    symlink(dir.join("elsewhere"), dir.join("receipts")).unwrap();
    assert!(receipt_path(&dir).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Every registry package of the lock file is named in the stated trust base.
#[test]
fn the_third_party_crates_listed_are_the_ones_locked() {
    let mut locked: Vec<&str> = include_str!("../Cargo.lock")
        .split("[[package]]")
        .filter(|block| block.contains("\nsource = "))
        .filter_map(|block| block.split('"').nth(1))
        .collect();
    let mut listed: Vec<&str> = THIRD_PARTY_LINKED
        .into_iter()
        .chain(THIRD_PARTY_LOCKED_ONLY)
        .collect();
    locked.sort_unstable();
    listed.sort_unstable();
    assert_eq!(locked, listed);
}

#[test]
fn every_error_says_which_kind_it_is() {
    for (e, kind) in [
        (Error::Document("w".into()), "document"),
        (Error::Encode("w".into()), "encoding"),
        (Error::Solve("w".into()), "solve"),
        (Error::Refuted("w".into()), "refuted"),
        (Error::Io("w".into()), "io"),
    ] {
        assert_eq!(e.to_string(), format!("{kind}: w"));
    }
}
