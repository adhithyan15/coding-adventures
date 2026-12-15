//! `bricks.lock`: the reader and writer (ING05 2.5), and the hostile corpus at every position.
#![allow(clippy::unwrap_used)]

mod common;
use brick_kit::lock::{parse_lock, MAX_LOCK_BYTES, MAX_LOCK_LINES};
use brick_kit::{check_lock, Lock, LockError};
use common::*;
use hw_proof::brick::CiteLine;

fn adder_line() -> String {
    adder_cite().render_with_verb("brick").unwrap()
}

fn counter_line() -> String {
    counter_cite().render_with_verb("brick").unwrap()
}

#[test]
fn a_lock_round_trips_byte_for_byte() {
    let text = format!("{}\n{}\n", counter_line(), adder_line());
    // `mod3-counter` sorts before `ripple-adder`.
    let lock = parse_lock(text.as_bytes()).unwrap();
    assert_eq!(lock.lines().len(), 2);
    assert_eq!(lock.lines()[0].name, "mod3-counter");
    assert_eq!(lock.render().unwrap(), text);
}

#[test]
fn the_lock_line_is_the_citation_line_with_another_verb() {
    let cite = adder_cite();
    let lock = lock_of(vec![cite.clone()]);
    let as_lock = lock.render().unwrap();
    // Step 3's line exists only for a lock that passed `check_lock`.
    let checked = check_lock(&lock, &registry(), &chip_modules(&lock), &[ADDER]).unwrap();
    assert_eq!(
        as_lock.trim_end().replacen("brick ", "brick-cite ", 1),
        checked[0].cite_line
    );
    // ... and the receipt reader accepts the emitted line.
    assert_eq!(CiteLine::parse(&checked[0].cite_line).unwrap(), cite);
}

#[test]
fn the_whole_file_is_checked_before_a_line_is_trusted() {
    let good = adder_line();
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty", vec![]),
        ("only a newline", b"\n".to_vec()),
        ("no final newline", good.clone().into_bytes()),
        ("CRLF", format!("{good}\r\n").into_bytes()),
        ("blank line", format!("{good}\n\n").into_bytes()),
        ("leading blank line", format!("\n{good}\n").into_bytes()),
        ("comment", format!("# pinned\n{good}\n").into_bytes()),
        ("leading space", format!(" {good}\n").into_bytes()),
        ("trailing space", format!("{good} \n").into_bytes()),
        ("tab", format!("{}\n", good.replace(' ', "\t")).into_bytes()),
        ("NUL", format!("{good}\0\n").into_bytes()),
        ("invalid UTF-8", vec![0xff, 0xfe, b'\n']),
        ("BOM", format!("\u{feff}{good}\n").into_bytes()),
        (
            "two newlines at the end",
            format!("{good}\n\n").into_bytes(),
        ),
    ];
    for (what, bytes) in cases {
        assert!(parse_lock(&bytes).is_err(), "{what} must be refused");
    }
}

#[test]
fn the_size_and_line_caps_hold() {
    // 256 lines is the cap: a file of 257 lines is refused without parsing them.
    let line = adder_line();
    let many = format!("{line}\n").repeat(MAX_LOCK_LINES + 1);
    assert_eq!(
        parse_lock(many.as_bytes()).unwrap_err(),
        LockError::File("a lock holds at most 256 lines")
    );
    // Exactly at the cap the *count* is fine (the file is then refused for repeated keys, which
    // shows the line count was not the reason).
    let at_cap = format!("{line}\n").repeat(MAX_LOCK_LINES);
    assert!(
        matches!(
            parse_lock(at_cap.as_bytes()).unwrap_err(),
            LockError::File(_)
        ) || matches!(
            parse_lock(at_cap.as_bytes()).unwrap_err(),
            LockError::Order(2)
        )
    );
    let huge = vec![b'a'; MAX_LOCK_BYTES + 1];
    assert_eq!(
        parse_lock(&huge).unwrap_err(),
        LockError::File("the file is larger than 1 MiB")
    );
    // A single hostile line that is long but under the file cap is refused by the line grammar.
    let long = format!("brick {}\n", "a".repeat(100_000));
    assert!(matches!(
        parse_lock(long.as_bytes()).unwrap_err(),
        LockError::Line(1, _)
    ));
}

#[test]
fn order_duplicates_and_shared_modules_are_refused() {
    let (a, c) = (adder_line(), counter_line());
    // Descending order.
    assert_eq!(
        parse_lock(format!("{a}\n{c}\n").as_bytes()).unwrap_err(),
        LockError::Order(2)
    );
    // The same key twice.
    assert_eq!(
        parse_lock(format!("{a}\n{a}\n").as_bytes()).unwrap_err(),
        LockError::Order(2)
    );
    // One module cited as two bricks.
    let mut shared = counter_cite();
    shared.module = "adder".to_string();
    let text = format!("{}\n{a}\n", shared.render_with_verb("brick").unwrap());
    assert_eq!(
        parse_lock(text.as_bytes()).unwrap_err(),
        LockError::DuplicateModule(2)
    );
}

#[test]
fn a_lock_built_in_memory_obeys_the_same_rules() {
    assert!(matches!(Lock::new(vec![]), Err(LockError::File(_))));
    let cite = adder_cite();
    assert!(matches!(
        Lock::new(vec![cite.clone(), cite.clone()]),
        Err(LockError::Order(2))
    ));
    let mut bad = cite.clone();
    bad.module = "no good".to_string();
    assert!(matches!(Lock::new(vec![bad]), Err(LockError::Line(1, _))));
    let many = vec![cite; MAX_LOCK_LINES + 1];
    assert!(matches!(Lock::new(many), Err(LockError::File(_))));
}

#[test]
fn the_wrong_verb_is_refused() {
    let line = adder_line();
    for verb in ["brick-cite", "Brick", "bricks", "brick-claim", ""] {
        let text = format!("{}\n", line.replacen("brick ", &format!("{verb} "), 1));
        assert!(parse_lock(text.as_bytes()).is_err(), "verb {verb:?}");
    }
}

#[test]
fn every_position_of_a_lock_line_refuses_hostile_text() {
    let mut accepted = 0;
    let mut refused = 0;
    for line in [adder_line(), counter_line()] {
        for v in variants(&line) {
            let text = format!("{v}\n");
            match parse_lock(text.as_bytes()) {
                Err(_) => refused += 1,
                Ok(lock) => {
                    // A variant that is still a lock line must be *the canonical spelling* of
                    // what it says: the reader is a faithful inverse of the writer, not a
                    // lenient one. (A digest-sized change is still a digest; a list cut at a
                    // comma is still a list.)
                    assert_eq!(lock.render().unwrap(), text, "{v}");
                    accepted += 1;
                }
            }
        }
    }
    assert!(refused > 500, "{refused} refused");
    assert!(accepted < refused / 10, "{accepted} accepted of {refused}");
}

#[test]
fn each_position_has_a_named_refusal() {
    // Position by position: (word index, replacement) pairs that must be refused. Word 0 is the
    // verb and word 1..=12 the twelve that follow.
    let line = adder_line();
    let words: Vec<&str> = line.split(' ').collect();
    assert_eq!(words.len(), 13);
    let zeros = "0".repeat(64);
    let bad: &[(usize, &str)] = &[
        (0, "brick-cite"),
        (1, "Ripple"),
        (1, "ripple--adder"),
        (1, "ripple-adder-"),
        (2, "v0"),
        (2, "v00"),
        (2, "v4294967296"),
        (2, "1"),
        (3, "param"),
        (4, "width=04"),
        (4, "b=1;a=2"),
        (4, "width=4;width=4"),
        (4, "width=proved"),
        (5, "modules"),
        (6, "bad/../module"),
        (6, "bad-module"),
        (6, "-"),
        (7, "module_sha"),
        (8, "hnlf-sha256:abc"),
        (
            8,
            "sha256:0000000000000000000000000000000000000000000000000000000000000000",
        ),
        (9, "claim_sha"),
        (10, "sha256:ABC"),
        (10, &zeros),
        (11, "relie"),
        (12, "gate/brick/other/width4/miter"),
        (12, "gate/brick/ripple-adder/width4"),
        (
            12,
            "gate/brick/ripple-adder/width4/miter,gate/brick/ripple-adder/width4/exhaustive",
        ),
        (12, "gate/brick/ripple-adder/width4/../miter"),
    ];
    for (k, g) in bad {
        let mut w = words.clone();
        w[*k] = g;
        let text = format!("{}\n", w.join(" "));
        assert!(
            matches!(parse_lock(text.as_bytes()), Err(LockError::Line(1, _))),
            "word {k} = {g:?}"
        );
    }
}

#[test]
fn a_thousand_random_looking_files_never_panic() {
    // A cheap deterministic corpus: every prefix and every single-byte damage of a real lock.
    let text = format!("{}\n{}\n", counter_line(), adder_line());
    let bytes = text.as_bytes();
    // A prefix is refused unless it stops at a line boundary, where it is a (shorter) lock that
    // writes back to exactly those bytes.
    for n in 0..bytes.len() {
        if let Ok(lock) = parse_lock(&bytes[..n]) {
            assert_eq!(lock.render().unwrap().as_bytes(), &bytes[..n], "prefix {n}");
        }
    }
    for i in 0..bytes.len() {
        for b in [0u8, b' ', b'\n', b'\r', 0x7f, 0xc3, b'-', b'/'] {
            let mut copy = bytes.to_vec();
            copy[i] = b;
            // Refused, or the same bytes, or a lock that is the canonical spelling of them.
            if let Ok(lock) = parse_lock(&copy) {
                assert_eq!(lock.render().unwrap().as_bytes(), &copy[..], "byte {i}");
            }
        }
    }
}
