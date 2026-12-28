//! # Word boundaries and `after` / `before` windows
//!
//! Three independent answers are compared with the VM's: the exhaustive
//! matcher of `support/oracle.rs`, which reads the definitions literally; the
//! `regex` crate, for `\b`; and hand-written cases at the edges.

#[allow(dead_code)] // not every helper of the oracle is needed here
#[path = "support/oracle.rs"]
mod oracle;
#[allow(dead_code)]
#[path = "support/smith.rs"]
mod smith;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use oracle::{all_matches, conflict, Policy};
use safex_vm::ir::{LineFamily, NodeId, PositionKind};
use safex_vm::{CheckedPattern, CompileError, Extent, Ir, Limits, NodeKind, Operation, Pattern};
use smith::{feature, Choices, Config};

const SEED: u64 = 0x5AFE_2100_0008;

struct Seeded(SplitMix64);

impl Choices for Seeded {
    fn below(&mut self, n: u64) -> u64 {
        self.0.bounded(n)
    }
}

fn seeded(index: u64) -> Seeded {
    Seeded(SplitMix64::new(
        SEED.wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
    ))
}

fn pattern(extent: Extent, f: impl FnOnce(&mut Ir) -> NodeId) -> Pattern {
    let mut ir = Ir::new();
    let root = f(&mut ir);
    ir.finish(root, extent)
}

fn compile(p: &Pattern) -> CheckedPattern {
    CheckedPattern::compile(p, Limits::default()).unwrap_or_else(|e| panic!("{e}: {p:?}"))
}

fn refused(p: &Pattern) -> CompileError {
    CheckedPattern::compile(p, Limits::default()).expect_err("must be refused")
}

fn spans(p: &CheckedPattern, text: &str) -> Vec<(usize, usize)> {
    let all = if p.allowed_operations().allows(Operation::FindAll) {
        p.find_all(text).expect("within budget")
    } else {
        p.find(text).expect("within budget").into_iter().collect()
    };
    all.iter().map(|m| (m.span.start, m.span.end)).collect()
}

/// `word` between two word boundaries.
fn whole_word(extent: Extent, word: &str) -> Pattern {
    pattern(extent, |ir| {
        let before = ir.position(PositionKind::WordBoundary);
        let word = ir.literal(word);
        let after = ir.position(PositionKind::WordBoundary);
        ir.seq(&[before, word, after])
    })
}

/// `x`, with a window on one side of it.
fn beside(x: &str, behind: bool, negated: bool, what: &str) -> Pattern {
    pattern(Extent::Search, |ir| {
        let what = ir.literal(what);
        let window = ir.context(behind, negated, what);
        let x = ir.literal(x);
        if behind {
            ir.seq(&[window, x])
        } else {
            ir.seq(&[x, window])
        }
    })
}

// --- Word boundaries ------------------------------------------------------------

#[test]
fn the_word_set_is_ascii_letters_digits_and_underscore() {
    let p = compile(&whole_word(Extent::Search, "if"));
    assert_eq!(
        spans(&p, "if x iff _if if_ 9if if9 (if) if"),
        [(0, 2), (26, 28), (30, 32)]
    );
    // Nothing outside ASCII is a word character, whatever Unicode says.
    assert_eq!(spans(&p, "éifé λif\u{301}"), [(2, 4), (9, 11)]);
    assert_eq!(
        spans(&p, "if\r\nif\rif\nif"),
        [(0, 2), (4, 6), (7, 9), (10, 12)]
    );
    for c in (0..128_u8).map(char::from) {
        let word = c.is_ascii_alphanumeric() || c == '_';
        assert_eq!(p.is_match(&format!("{c}if")).unwrap(), !word, "{c:?}");
    }
}

/// Every position of every text: `\b` and `\B` against the `regex` crate with
/// Unicode off, whose word set is the same.
#[test]
fn word_boundaries_agree_with_the_regex_crate() {
    let alphabet = ['a', 'Z', '0', '_', ' ', '-', '\r', '\n', 'é', '\u{10FFFF}'];
    let mut compared = 0;
    for (kind, theirs) in [
        (PositionKind::WordBoundary, r"(?-u:\b)"),
        (PositionKind::NotWordBoundary, r"(?-u:\B)"),
    ] {
        let ours = compile(&pattern(Extent::Search, |ir| ir.position(kind)));
        let theirs = regex::bytes::Regex::new(theirs).unwrap();
        for index in 0..4_000 {
            let mut c = seeded(index);
            let length = c.below(12);
            let text: String = (0..length)
                .map(|_| alphabet[c.below(10) as usize])
                .collect();
            // Their `\B` also holds inside a multi-byte character; SafeX only
            // looks between characters.
            let expected: Vec<(usize, usize)> = (0..=text.len())
                .filter(|&at| text.is_char_boundary(at))
                .filter(|&at| {
                    theirs
                        .find_at(text.as_bytes(), at)
                        .is_some_and(|m| m.start() == at)
                })
                .map(|at| (at, at))
                .collect();
            assert_eq!(spans(&ours, &text), expected, "{kind:?} {text:?}");
            compared += 1;
        }
    }
    assert_eq!(compared, 8_000);
}

/// A word test is not made easier by cutting the text, so the check must look
/// at matches that start and end inside it.
#[test]
fn ambiguity_that_needs_a_word_character_outside_the_match_is_found() {
    for (name, before, after) in [
        ("before", Some(PositionKind::NotWordBoundary), None),
        ("after", None, Some(PositionKind::NotWordBoundary)),
    ] {
        let p = pattern(Extent::Search, |ir| {
            let mut steps = Vec::new();
            if let Some(kind) = before {
                steps.push(ir.position(kind));
            }
            let x = ir.literal("a");
            let x = ir.capture("x", x);
            let y = ir.literal("a");
            let y = ir.capture("y", y);
            steps.push(ir.choice(&[x, y]));
            if let Some(kind) = after {
                steps.push(ir.position(kind));
            }
            ir.seq(&steps)
        });
        let e = refused(&p);
        assert_eq!(e.id.as_str(), "SFX-AMBIG-002", "{name}");
        let witness = e.ambiguity.unwrap().witness;
        assert_eq!(witness, "aa", "{name}");
        assert!(conflict(&p, &witness), "{name}");
    }
}

// --- Windows --------------------------------------------------------------------

#[test]
fn after_and_before_look_without_consuming() {
    let text = "$12 USD12 12% 12";
    assert_eq!(
        spans(&compile(&beside("12", true, false, "$")), text),
        [(1, 3)]
    );
    assert_eq!(
        spans(&compile(&beside("12", true, true, "$")), text),
        [(7, 9), (10, 12), (14, 16)]
    );
    assert_eq!(
        spans(&compile(&beside("12", false, false, "%")), text),
        [(10, 12)]
    );
    assert_eq!(
        spans(&compile(&beside("12", false, true, "%")), text),
        [(1, 3), (7, 9), (14, 16)]
    );
}

#[test]
fn windows_at_the_edges_and_across_multi_byte_characters() {
    let p = compile(&beside("x", true, false, "é€"));
    assert_eq!(spans(&p, "é€x é€ €x x"), [(5, 6)]);
    assert_eq!(spans(&p, "x"), []);
    let p = compile(&beside("x", false, false, "é€"));
    assert_eq!(spans(&p, "xé€ xé"), [(0, 1)]);
    assert_eq!(spans(&p, "x"), []);
    // At the very start and end of the text, `not` holds.
    assert_eq!(
        spans(&compile(&beside("x", true, true, "a")), "x"),
        [(0, 1)]
    );
    assert_eq!(
        spans(&compile(&beside("x", false, true, "a")), "x"),
        [(0, 1)]
    );
}

#[test]
fn under_each_line_a_window_never_looks_across_a_break() {
    let p = |behind| {
        compile(&pattern(Extent::EachLine(LineFamily::Safex), |ir| {
            let breaks = ir.add(NodeKind::Set {
                ranges: vec![(10, 10), (13, 13), (97, 97)],
            });
            let window = ir.context(behind, false, breaks);
            let x = ir.literal("x");
            if behind {
                ir.seq(&[window, x])
            } else {
                ir.seq(&[x, window])
            }
        }))
    };
    assert_eq!(spans(&p(true), "a\nx\r\nx\rx"), []);
    assert_eq!(spans(&p(false), "x\na\r\nx\ra"), []);
}

#[test]
fn what_a_window_may_hold() {
    let inside = |f: fn(&mut Ir) -> NodeId| {
        pattern(Extent::Search, |ir| {
            let child = f(ir);
            ir.context(false, false, child)
        })
    };
    let placement: [fn(&mut Ir) -> NodeId; 3] = [
        |ir| {
            let a = ir.literal("a");
            ir.capture("x", a)
        },
        |ir| ir.scan_up_to(&["a"], false),
        |ir| {
            let a = ir.literal("a");
            ir.context(true, false, a)
        },
    ];
    for f in placement {
        assert_eq!(refused(&inside(f)).id.as_str(), "SFX-IR-003");
    }
    let too_long: [fn(&mut Ir) -> NodeId; 3] = [
        |ir| {
            let a = ir.literal("a");
            ir.repeat(a, 0, None)
        },
        |ir| {
            let a = ir.literal("a");
            ir.repeat(a, 0, Some(257))
        },
        |ir| {
            let a = ir.literal("ab");
            ir.repeat(a, 0, Some(200))
        },
    ];
    for f in too_long {
        assert_eq!(refused(&inside(f)).id.as_str(), "SFX-LIM-003");
    }
    compile(&inside(|ir| {
        let a = ir.literal("a");
        ir.repeat(a, 0, Some(256))
    }));
    // Nothing repeated without bound is still nothing.
    compile(&inside(|ir| {
        let nothing = ir.seq(&[]);
        ir.repeat(nothing, 0, None)
    }));
}

/// The check takes every window to pass. What it then finds may not happen;
/// such a pattern is refused as not analysed, never accepted and never
/// reported with a false witness.
#[test]
fn a_window_that_alone_prevents_an_ambiguity_is_not_analysed() {
    let p = pattern(Extent::Search, |ir| {
        let a = ir.literal("a");
        let x = ir.capture("x", a);
        let never = ir.literal("b");
        let window = ir.context(false, false, never);
        let impossible = ir.literal("c");
        let a = ir.literal("a");
        let y = ir.capture("y", a);
        let y = ir.seq(&[y, window, impossible]);
        let y = ir.repeat(y, 0, Some(1));
        ir.choice(&[x, y])
    });
    let e = CheckedPattern::compile(&p, Limits::default());
    if let Err(e) = e {
        assert_eq!(e.id.as_str(), "SFX-LIM-007", "{e}");
    }
    let p = pattern(Extent::Search, |ir| {
        let a = ir.literal("a");
        let x = ir.capture("x", a);
        let b = ir.literal("b");
        let window = ir.context(true, false, b);
        let c = ir.literal("c");
        let never = ir.seq(&[c, window]);
        let never = ir.context(false, false, never);
        let a = ir.literal("a");
        let y = ir.capture("y", a);
        let y = ir.seq(&[never, y]);
        ir.choice(&[x, y])
    });
    assert_eq!(refused(&p).id.as_str(), "SFX-IR-003");
    let p = pattern(Extent::Search, |ir| {
        let never = ir.literal("b");
        let window = ir.context(false, false, never);
        let a = ir.literal("a");
        let y = ir.capture("y", a);
        let y = ir.seq(&[window, y]);
        let a = ir.literal("a");
        let x = ir.capture("x", a);
        ir.choice(&[x, y])
    });
    let e = refused(&p);
    assert_eq!(e.id.as_str(), "SFX-LIM-007", "{e}");
    assert!(e.ambiguity.is_none());
}

// --- The property test against brute force ---------------------------------------

#[derive(Default, Debug)]
struct Counts {
    accepted: u64,
    witnesses: u64,
    refused_over: u64,
    matches: u64,
    with_window: u64,
    with_word: u64,
}

#[test]
fn matches_and_the_check_agree_with_brute_force() {
    let mut counts = Counts::default();
    let mut index = 0_u64;
    while counts.accepted + counts.witnesses < 6_000 {
        index += 1;
        let mut c = seeded(index ^ 0x00CC_0000);
        let mut config = Config {
            depth: 3,
            features: feature::ALL & !feature::UNICODE,
            ..Config::default()
        };
        if c.below(2) == 0 {
            config = config.swarm(&mut c);
            config.features |= feature::WORD | feature::CONTEXT;
        }
        let tree = smith::tree(&mut c, &config);
        let p = tree.pattern(smith::extent(&mut c));
        let windows = p
            .nodes
            .iter()
            .any(|n| matches!(n.kind, NodeKind::Context { .. }));
        let words = p.nodes.iter().any(|n| {
            matches!(
                n.kind,
                NodeKind::Position(PositionKind::WordBoundary | PositionKind::NotWordBoundary)
            )
        });
        if !windows && !words {
            continue;
        }
        match CheckedPattern::compile(&p, Limits::default()) {
            Ok(checked) => {
                counts.accepted += 1;
                counts.with_window += u64::from(windows);
                counts.with_word += u64::from(words);
                for _ in 0..24 {
                    let text = smith::text(&mut c, &config, 9);
                    assert!(
                        !conflict(&p, &text),
                        "case {index}: missed on {text:?}: {p:?}"
                    );
                    let expected: Vec<(usize, usize)> =
                        all_matches(&p, &text, Policy::LeftmostLongest)
                            .iter()
                            .map(|w| (w.start, w.end))
                            .collect();
                    let got = spans(&checked, &text);
                    let n = if checked.allowed_operations().allows(Operation::FindAll) {
                        expected.len()
                    } else {
                        expected.len().min(1)
                    };
                    assert_eq!(got, expected[..n], "case {index} {text:?}: {p:?}");
                    counts.matches += got.len() as u64;
                }
            }
            Err(e) => {
                if let Some(found) = &e.ambiguity {
                    counts.witnesses += 1;
                    assert!(
                        conflict(&p, &found.witness),
                        "case {index}: false witness {:?}: {p:?}",
                        found.witness
                    );
                } else {
                    let id = e.id.as_str();
                    assert!(
                        id == "SFX-LIM-007" || id == "SFX-LIM-003",
                        "case {index}: {e}: {p:?}"
                    );
                    counts.refused_over += 1;
                }
            }
        }
    }
    println!("context and word boundary, seed {SEED:#x}: {counts:?}");
    assert!(counts.with_window > 1_000, "{counts:?}");
    assert!(counts.with_word > 1_000, "{counts:?}");
    assert!(counts.matches > 10_000, "{counts:?}");
    assert!(counts.refused_over < 600, "{counts:?}");
}

// --- Metamorphic relations ------------------------------------------------------

/// Asking for what is about to be read changes nothing: `before "ab" "ab"` is
/// `"ab"`, and `"ab" after "ab"` is `"ab"`.
#[test]
fn a_window_over_what_is_read_anyway_changes_nothing() {
    let plain = compile(&pattern(Extent::Search, |ir| ir.literal("ab")));
    let before = compile(&pattern(Extent::Search, |ir| {
        let seen = ir.literal("ab");
        let window = ir.context(false, false, seen);
        let read = ir.literal("ab");
        ir.seq(&[window, read])
    }));
    let after = compile(&pattern(Extent::Search, |ir| {
        let read = ir.literal("ab");
        let seen = ir.literal("ab");
        let window = ir.context(true, false, seen);
        ir.seq(&[read, window])
    }));
    for index in 0..2_000 {
        let mut c = seeded(index ^ 0x00DD_0000);
        let text = smith::text(&mut c, &Config::default(), 24);
        assert_eq!(spans(&before, &text), spans(&plain, &text), "{text:?}");
        assert_eq!(spans(&after, &text), spans(&plain, &text), "{text:?}");
    }
}
