//! The committed receipt, and what it may say.

use hw_proof::labels::forbidden_word_in;
use hw_proof::Limits;
use ingot4_warrant::cli::{parse, read, run, write, DEFAULT_RECEIPT, MAX_RECEIPT};
use ingot4_warrant::doc::{edit, SOURCE};
use ingot4_warrant::miter::classes;
use ingot4_warrant::receipt::{committed, control, render, Sabotage, SABOTAGE};
use ingot4_warrant::Error;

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
fn the_command_line_is_small_and_refuses_the_rest() {
    assert!(parse(&args(&["gen"])).unwrap().0);
    let (generate, path) = parse(&args(&["check", "--receipt", "x.txt"])).unwrap();
    assert!(!generate);
    assert_eq!(path.to_str(), Some("x.txt"));
    assert_eq!(
        parse(&args(&["check"])).unwrap().1.to_str(),
        Some(DEFAULT_RECEIPT)
    );
    for bad in [
        &[][..],
        &["prove"],
        &["gen", "--out", "x"],
        &["gen", "--receipt"],
        &["gen", "--receipt", "../x"],
    ] {
        assert!(parse(&args(bad)).is_err(), "{bad:?}");
    }
}

#[test]
fn gen_then_check_round_trips_and_any_changed_byte_is_refused() {
    let dir = std::env::temp_dir().join(format!("ingot4-warrant-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("receipt.txt");
    let p = path.to_str().unwrap();
    let mut out = Vec::new();
    run(&args(&["gen", "--receipt", p]), &mut out).unwrap();
    assert_eq!(out, COMMITTED.as_bytes());
    run(&args(&["check", "--receipt", p]), &mut Vec::new()).unwrap();
    write(&path, &COMMITTED.replacen("checked", "Checked", 1)).unwrap();
    let e = run(&args(&["check", "--receipt", p]), &mut Vec::new()).unwrap_err();
    assert!(matches!(e, Error::Refuted(_)), "{e}");

    // Not a regular file, too large, absent, or in no directory.
    assert!(read(&dir).is_err());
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
    let other = dir.join("again.txt");
    assert!(run(
        &args(&["gen", "--receipt", other.to_str().unwrap()]),
        &mut Closed
    )
    .is_err());
    std::fs::remove_dir_all(&dir).unwrap();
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
