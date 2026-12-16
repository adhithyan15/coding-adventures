//! Error messages: every refusal reads as a sentence, and untrusted text in a message is
//! shortened, made printable and kept free of the words a receipt never contains.
#![allow(clippy::unwrap_used)]

mod common;
use brick_kit::versions::MAX_VERSION_ROWS;
use brick_kit::{
    check_lock, CheckError, LockError, Mismatch, Registration, Registry, VersionRow, VersionsError,
};
use common::*;
use hw_proof::brick::BrickError;
use hw_proof::BrickKind;

#[test]
fn untrusted_text_in_a_message_is_tamed() {
    let r = registry();
    // A control character, a long name and a forbidden word.
    let nasty = r.lookup("a\nb\u{7}", 1, "w=1").unwrap_err().to_string();
    assert!(!nasty.contains('\n') && nasty.contains("a?b?"), "{nasty}");
    let long = r
        .lookup(&"x".repeat(1000), 1, "w=1")
        .unwrap_err()
        .to_string();
    assert!(long.len() < 200, "{}", long.len());
    let word = r.lookup("proved", 1, "w=1").unwrap_err().to_string();
    assert!(
        !word.contains("proved") && word.contains("withheld"),
        "{word}"
    );
}

#[test]
fn check_errors_read_as_sentences() {
    let lock = lock_of(vec![adder_cite()]);
    let modules = chip_modules(&lock);
    let reg = registry();
    let stale = |_: &str| Some(format!("hnlf-sha256:{}", "1".repeat(64)));
    let e1 = check_lock(&lock, &reg, &stale, &[ADDER]).unwrap_err();
    assert!(e1.to_string().contains("not the pinned module-sha"), "{e1}");
    let e2 = check_lock(&lock, &Registry::new(), &modules, &[ADDER]).unwrap_err();
    assert!(e2.to_string().contains("not registered"), "{e2}");
    let e3 = check_lock(&lock, &reg, &modules, &["x"]).unwrap_err();
    assert!(e3.to_string().starts_with("brick receipt:"), "{e3}");
    let e4 = check_lock(&lock, &reg, &modules, &[]).unwrap_err();
    assert!(e4.to_string().contains("line 1"), "{e4}");
    let mut wrong = Registry::new();
    wrong
        .register(
            Registration::new("ripple-adder", 1, BrickKind::Seq)
                .param_set("width=4", "adder")
                .invariant("inv"),
        )
        .unwrap();
    let e5 = check_lock(&lock, &wrong, &modules, &[ADDER]).unwrap_err();
    assert!(
        e5.to_string().contains("differs from its registration"),
        "{e5}"
    );
    let _ = CheckError::DuplicateClaim("k".into()).to_string();
}

#[test]
fn lock_errors_read_as_sentences() {
    for (e, word) in [
        (LockError::File("why"), "why"),
        (LockError::Line(3, BrickError::Name("n")), "line 3"),
        (LockError::Order(4), "strictly ascending"),
        (LockError::DuplicateModule(5), "earlier line"),
    ] {
        assert!(e.to_string().contains(word), "{e}");
    }
}

#[test]
fn mismatches_read_as_sentences() {
    for (m, word) in [
        (Mismatch::UnknownBrick("x".into()), "not a registered brick"),
        (Mismatch::Version("x".into(), 2, 1), "v2"),
        (Mismatch::UnknownParams("k".into()), "parameter set"),
        (
            Mismatch::Kind("k".into(), BrickKind::Comb, BrickKind::Seq),
            "registered as comb but its claim says seq",
        ),
        (
            Mismatch::MissingInvariant("k".into(), "inv".into()),
            "no rows",
        ),
        (
            Mismatch::UndeclaredInvariant("k".into(), "inv".into()),
            "does not declare",
        ),
        (
            Mismatch::MissingParamSet("k".into(), "w=1".into()),
            "no claim",
        ),
        (Mismatch::Empty, "no brick-claim"),
    ] {
        assert!(m.to_string().contains(word), "{m}");
    }
}

#[test]
fn render_versions_validates_what_it_writes() {
    let bad = VersionRow {
        name: "Bad".into(),
        version: 1,
        params: "w=1".into(),
        module_sha: format!("hnlf-sha256:{}", "a".repeat(64)),
    };
    assert!(matches!(
        brick_kit::render_versions(&[bad]).unwrap_err(),
        VersionsError::Brick(2, _)
    ));
    let one = VersionRow::new("a", 1, "w=1", &format!("hnlf-sha256:{}", "a".repeat(64))).unwrap();
    let many = vec![one; MAX_VERSION_ROWS + 1];
    assert_eq!(
        brick_kit::render_versions(&many).unwrap_err(),
        VersionsError::File("too many rows")
    );
}
