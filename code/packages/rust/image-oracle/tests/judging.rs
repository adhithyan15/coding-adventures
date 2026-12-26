//! Metrics, tolerance, verdict table, PNM, relations, known list, report.

// Test code may relax the BR10 no-panic and numeric sets (section 3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::panic_in_result_fn
)]

mod support;

use gallery_corpus::{CorpusError, Format, StoreError, Validity};
use image_oracle::codec::{attempt, Attempt, MAX_REFUSAL_BYTES};
use image_oracle::known::{MAX_KNOWN_BYTES, MAX_KNOWN_ROWS};
use image_oracle::pnm::{self, PnmError};
use image_oracle::relations::{determinism, prefixes, restart_twin};
use image_oracle::{
    check_case, check_corpus, compare, judge, tolerance_for, CheckKind, CommittedReference,
    CompareError, Decoded, KnownError, KnownList, Metrics, Reference, ReferenceDecoder,
    ReferenceError, Refusal, RunLimits, Tolerance, Verdict,
};
use support::{clean, corpus_of, grey, one_case, Fixed, Scripted};

#[test]
fn metrics_are_exact_and_locate_the_first_difference() {
    let a = grey(3, 2, 10);
    let mut b = a.clone();
    b.data[4 * 4 + 1] = 13;
    b.data[4 * 5] = 9;
    assert_eq!(
        compare(&a, &b),
        Ok(Metrics {
            max: 3,
            sum: 4,
            samples: 24,
            first_difference: Some((1, 1)),
        })
    );
    assert_eq!(compare(&a, &grey(2, 3, 10)), Err(CompareError::Size));
    let mut short = a.clone();
    short.data.pop();
    assert_eq!(compare(&short, &a), Err(CompareError::Buffer));
    assert_eq!(compare(&a, &short), Err(CompareError::Buffer));
}

#[test]
fn the_jpeg_rule_bounds_both_the_maximum_and_the_mean() {
    let jpeg = tolerance_for(Format::Jpeg);
    let metrics = |max, sum| Metrics {
        max,
        sum,
        samples: 10,
        first_difference: None,
    };
    // max 3 passes, 4 fails; mean 0.5 passes, 0.6 fails.
    assert!(jpeg.allows(&metrics(3, 5)));
    assert!(!jpeg.allows(&metrics(4, 4)));
    assert!(!jpeg.allows(&metrics(1, 6)));
    assert!(jpeg.allows(&metrics(0, 0)));
    let exact = tolerance_for(Format::Gif);
    assert!(exact.allows(&metrics(0, 0)));
    assert!(!exact.allows(&metrics(1, 1)));
}

#[test]
fn every_cell_of_the_verdict_table() {
    let image = grey(2, 1, 7);
    let ok = |damaged| {
        Attempt::Ok(Decoded {
            image: image.clone(),
            damaged,
        })
    };
    let other = Attempt::Ok(Decoded {
        image: grey(2, 1, 9),
        damaged: false,
    });
    let refused = Attempt::Refused(Refusal::new("no"));
    let good = Ok(Reference::Image(image.clone()));
    let damaged = Ok(Reference::Damaged);
    let none: Result<Reference, ReferenceError> = Err(ReferenceError::Unavailable);
    let t: Tolerance = tolerance_for(Format::Gif);
    let cells = [
        (true, ok(false), &good, Verdict::Match),
        (true, ok(true), &good, Verdict::FalseRefusal),
        (true, other.clone(), &good, Verdict::Mismatch),
        (false, ok(true), &damaged, Verdict::Rejected),
        (false, ok(false), &damaged, Verdict::FalseAccept),
        (false, refused.clone(), &damaged, Verdict::Rejected),
        // A supported case is a valid file: "damaged" means a bad reference.
        (true, ok(true), &damaged, Verdict::Inconclusive),
        (true, ok(false), &damaged, Verdict::Inconclusive),
        (true, refused.clone(), &good, Verdict::FalseRefusal),
        (false, refused.clone(), &good, Verdict::Unsupported),
        (true, refused.clone(), &damaged, Verdict::Inconclusive),
        (true, Attempt::Panicked, &good, Verdict::Crash),
        (true, Attempt::Panicked, &none, Verdict::Crash),
        (true, ok(false), &none, Verdict::Inconclusive),
    ];
    for (supported, attempt, reference, expected) in cells {
        let got = judge(supported, Validity::Known, &attempt, reference, t, 100);
        assert_eq!(got, expected);
    }
    assert_eq!(
        judge(true, Validity::Known, &ok(false), &good, t, 1),
        Verdict::OverBudget
    );
    for verdict in [
        Verdict::Match,
        Verdict::Unsupported,
        Verdict::Rejected,
        Verdict::Mismatch,
        Verdict::FalseRefusal,
        Verdict::FalseAccept,
        Verdict::Crash,
        Verdict::OverBudget,
        Verdict::Inconclusive,
    ] {
        assert_eq!(Verdict::parse(verdict.name()), Some(verdict));
        let passing = matches!(
            verdict,
            Verdict::Match | Verdict::Unsupported | Verdict::Rejected
        );
        assert_eq!(verdict.is_failure(), !passing);
    }
    assert_eq!(Verdict::parse("fine"), None);
}

#[test]
fn pnm_reads_colour_and_grey_with_comments() {
    let rgb = pnm::parse(b"P6\n# c\n1 1\n255\n\x01\x02\x03", 1).unwrap();
    assert_eq!(rgb.data, [1, 2, 3, 255]);
    let g = pnm::parse(b"P5 2 1 255 \x05\x06", 2).unwrap();
    assert_eq!(g.data, [5, 5, 5, 255, 6, 6, 6, 255]);
}

#[test]
fn pnm_refusals_are_typed() {
    let cases: [(&[u8], PnmError); 14] = [
        (b"", PnmError::Magic),
        (b"P3\n1 1\n255\n", PnmError::Magic),
        (b"P6", PnmError::Header),
        (b"P61 1 255\n", PnmError::Header),
        (b"P6 x", PnmError::Header),
        (b"P6 99999999999 1 255\n", PnmError::Header),
        (b"P6 00000000001 1 255\n", PnmError::Header),
        (b"P6 1 1 65535\n", PnmError::Maxval),
        (b"P6 1 1 255", PnmError::Header),
        (b"P6 1 1 255x", PnmError::Header),
        (b"P6 0 1 255\n", PnmError::Size),
        (b"P6 3 1 255\n", PnmError::Size),
        (b"P6 1 1 255\n\x01\x02", PnmError::Length),
        (b"P6 1 1 255\n\x01\x02\x03\x04", PnmError::Length),
    ];
    for (bytes, error) in cases {
        assert_eq!(pnm::parse(bytes, 2), Err(error), "{bytes:?}");
    }
    assert_eq!(pnm::parse(b"P6 # no end", 2), Err(PnmError::Header));
    assert_eq!(pnm::from_raster(1, 1, 0, &[], 2), Err(PnmError::Length));
    assert_eq!(pnm::from_raster(1, 1, 2, &[0, 0], 2), Err(PnmError::Length));
}

#[test]
fn refusal_messages_are_short_and_printable() {
    let refusal = Refusal::new(&format!("a\u{1b}[31m\n{}", "é".repeat(500)));
    assert_eq!(refusal.message().len(), MAX_REFUSAL_BYTES);
    assert!(refusal.message().starts_with("a?[31m?"));
}

#[test]
fn committed_references_are_checked_before_they_are_believed() {
    let (store, manifest) = one_case();
    let case = &manifest.cases()[0];
    let read = |store: &dyn gallery_corpus::ByteStore| {
        CommittedReference::new(store, 64, 4).reference(case, b"IN")
    };
    assert_eq!(read(&store), Ok(Reference::Image(grey(2, 1, 7))));

    let mut changed = store.clone();
    changed.insert("ref", b"P6\n2 1\n255\n\0\0\0\0\0\0".to_vec());
    assert_eq!(
        read(&changed),
        Err(ReferenceError::Corpus(CorpusError::DigestMismatch))
    );
    let empty = gallery_corpus::MemoryStore::new();
    assert_eq!(
        read(&empty),
        Err(ReferenceError::Corpus(CorpusError::Store(
            StoreError::NotFound
        )))
    );
    let (bad, manifest) = corpus_of(b"IN", b"nope", "-");
    assert_eq!(
        CommittedReference::new(&bad, 64, 4).reference(&manifest.cases()[0], b""),
        Err(ReferenceError::Pnm(PnmError::Magic))
    );
    let (wrong, manifest) = corpus_of(b"IN", b"P5 1 1 255 \0", "-");
    assert_eq!(
        CommittedReference::new(&wrong, 64, 4).reference(&manifest.cases()[0], b""),
        Err(ReferenceError::Size)
    );
    for error in [
        ReferenceError::Unavailable,
        ReferenceError::Corpus(CorpusError::DigestMismatch),
        ReferenceError::Pnm(PnmError::Magic),
        ReferenceError::Size,
    ] {
        assert!(!error.to_string().is_empty());
    }
}

fn found(codec: &dyn image_oracle::CodecUnderTest, input: &[u8], step: usize) -> (Verdict, u64) {
    let finding = prefixes(codec, input, step);
    (finding.verdict, finding.bad)
}

#[test]
fn a_wrong_prefix_outranks_an_accepted_one_and_is_measured() {
    // Short prefixes are accepted as the whole picture with one other pixel
    // value (false accept); the longest is flagged with the wrong size.
    let codec = Scripted::new(|_, b| {
        Ok(Decoded {
            image: grey(if b.len() == 3 { 2 } else { 1 }, 1, b.len() as u8),
            damaged: b.len() == 3,
        })
    });
    let finding = prefixes(&codec, b"abcd", 1);
    assert_eq!(finding.verdict, Verdict::Mismatch);
    // Lengths 0 to 2 differ from the full picture by 4, 3 and 2 in three
    // channels; length 3 has another size.
    assert_eq!(finding.detail(), "bad=4 max=255 sum=27");
}

#[test]
fn prefix_relation() {
    // Refuses all prefixes: fine.
    let strict = Scripted::new(|_, b| {
        if b.len() == 4 {
            clean(grey(1, 1, 0))
        } else {
            Err(Refusal::new("cut"))
        }
    });
    assert_eq!(found(&strict, b"abcd", 1), (Verdict::Match, 0));
    // The same pixels from a prefix are not corruption.
    let same = Scripted::new(|_, _| clean(grey(1, 1, 0)));
    assert_eq!(found(&same, b"abcd", 2), (Verdict::Match, 0));
    // Other pixels, unflagged: false accept, at the first such length.
    let silent = Scripted::new(|_, b| clean(grey(1, 1, b.len() as u8)));
    assert_eq!(found(&silent, b"abcd", 1), (Verdict::FalseAccept, 4));
    // Flagged, same size: fine. Flagged, other size: mismatch.
    let flagged = |width: u32| {
        Scripted::new(move |_, b| {
            Ok(Decoded {
                image: grey(if b.len() < 4 { width } else { 1 }, 1, 0),
                damaged: b.len() < 4,
            })
        })
    };
    assert_eq!(found(&flagged(1), b"abcd", 1), (Verdict::Match, 0));
    assert_eq!(found(&flagged(2), b"abcd", 1), (Verdict::Mismatch, 4));
    // The whole file is refused: a clean prefix is still wrong, a flagged one not.
    let whole = |damaged| {
        Scripted::new(move |_, b| {
            if b.len() == 4 {
                Err(Refusal::new("no"))
            } else {
                Ok(Decoded {
                    image: grey(1, 1, 0),
                    damaged,
                })
            }
        })
    };
    assert_eq!(found(&whole(false), b"abcd", 1), (Verdict::FalseAccept, 4));
    assert_eq!(found(&whole(true), b"abcd", 1), (Verdict::Match, 0));
    // A panic outranks an earlier failure.
    let panics = Scripted::new(|_, b| {
        assert!(b.len() != 2, "boom");
        clean(grey(1, 1, b.len() as u8))
    });
    assert_eq!(found(&panics, b"abcd", 1), (Verdict::Crash, 4));
    // Step 0 means 1; the last prefix is always tried.
    let calls = Scripted::new(|_, _| Err(Refusal::new("")));
    prefixes(&calls, b"abcdefg", 0);
    assert_eq!(calls.calls.get(), 1 + 7);
    prefixes(&calls, b"", 5);
}

fn twin(codec: &dyn image_oracle::CodecUnderTest, a: &[u8], b: &[u8]) -> Verdict {
    restart_twin(codec, a, b).0
}

#[test]
fn restart_and_determinism_relations() {
    let by_length = Scripted::new(|_, b| {
        if b.is_empty() {
            Err(Refusal::new("empty"))
        } else {
            assert!(b.len() < 9, "boom");
            clean(grey(1, 1, b.len() as u8))
        }
    });
    assert_eq!(twin(&by_length, b"ab", b"cd"), Verdict::Match);
    assert_eq!(twin(&by_length, b"ab", b"c"), Verdict::Mismatch);
    assert_eq!(twin(&by_length, b"", b"c"), Verdict::Mismatch);
    assert_eq!(twin(&by_length, b"c", b""), Verdict::Mismatch);
    assert_eq!(twin(&by_length, b"", b""), Verdict::Match);
    assert_eq!(twin(&by_length, b"123456789", b""), Verdict::Crash);
    assert_eq!(twin(&by_length, b"", b"123456789"), Verdict::Crash);
    assert_eq!(determinism(&by_length, b"ab"), Verdict::Match);
    assert_eq!(determinism(&by_length, b"123456789"), Verdict::Crash);
    assert_eq!(
        restart_twin(&by_length, b"ab", b"c").1,
        "max=1 sum=3 samples=4"
    );
    assert_eq!(
        restart_twin(&by_length, b"", b"c").1,
        "only the restart file is refused: empty"
    );
    assert_eq!(
        restart_twin(&by_length, b"c", b"").1,
        "only the twin is refused: empty"
    );
    let drifts = Scripted::new(|call, _| clean(grey(1, 1, call as u8)));
    assert_eq!(determinism(&drifts, b""), Verdict::Mismatch);
    assert_eq!(attempt(&by_length, b"123456789"), Attempt::Panicked);
}

const LINK: &str = "https://example.invalid/pull/1";

#[test]
fn the_known_list_parses_and_refuses() {
    let text = format!("# c\n\na\tpixels\tmismatch\t-\t{LINK}\na\tprefix\tfalse-accept\tbad=2 max=9 sum=9\t{LINK}\n");
    let list = KnownList::parse(text.as_bytes()).unwrap();
    assert_eq!(list.len(), 2);
    assert!(!list.is_empty());
    assert!(KnownList::default().is_empty());
    let row = list.expected("a", CheckKind::Pixels).unwrap();
    assert_eq!(
        (row.verdict, row.detail.as_str(), row.link.as_str()),
        (Verdict::Mismatch, "", LINK)
    );
    assert_eq!(list.expected("a", CheckKind::Repeat), None);
    assert_eq!(list.keys().count(), 2);
    for bad in [
        "a\tpixels\tmismatch\thttps://x",
        "a\tpixel\tmismatch\t-\thttps://x",
        "a\tpixels\twrong\t-\thttps://x",
        "a\tpixels\tmatch\t-\thttps://x",
        "a\tpixels\tinconclusive\t-\thttps://x",
        "a/b\tpixels\tmismatch\t-\thttps://x",
        "a\tpixels\tmismatch\t-\tsoon",
    ] {
        assert_eq!(
            KnownList::parse(bad.as_bytes()),
            Err(KnownError::Row { line: 1 }),
            "{bad}"
        );
    }
    let twice = format!("a\tpixels\tmismatch\t-\t{LINK}\na\tpixels\tcrash\t-\t{LINK}\n");
    assert_eq!(
        KnownList::parse(twice.as_bytes()),
        Err(KnownError::Duplicate { line: 2 })
    );
    assert_eq!(KnownList::parse(b"\xff"), Err(KnownError::NotUtf8));
    assert_eq!(
        KnownList::parse(&vec![b'#'; MAX_KNOWN_BYTES + 1]),
        Err(KnownError::TooLarge)
    );
    let many: String = (0..=MAX_KNOWN_ROWS)
        .map(|i| format!("c{i}\tpixels\tmismatch\t-\thttps://x\n"))
        .collect();
    assert_eq!(KnownList::parse(many.as_bytes()), Err(KnownError::TooLarge));
    for error in [
        KnownError::TooLarge,
        KnownError::NotUtf8,
        KnownError::Row { line: 1 },
        KnownError::Duplicate { line: 1 },
    ] {
        assert!(error.to_string().starts_with("known list"));
    }
    for kind in [
        CheckKind::Pixels,
        CheckKind::Repeat,
        CheckKind::Prefix,
        CheckKind::Restart,
    ] {
        assert_eq!(CheckKind::parse(kind.name()), Some(kind));
    }
    assert_eq!(CheckKind::parse("x"), None);
}

#[test]
fn known_rows_expect_failures_and_go_stale() {
    let (store, manifest) = one_case();
    let reference = CommittedReference::new(&store, 64, 4);
    let run = |codec: &Scripted, known: &str| {
        check_corpus(
            &manifest,
            &store,
            &[codec],
            &reference,
            &KnownList::parse(known.as_bytes()).unwrap(),
            RunLimits::default(),
        )
    };
    let wrong = Scripted::new(|_, b| {
        if b == b"IN" {
            clean(grey(2, 1, 9))
        } else {
            Err(Refusal::new("cut"))
        }
    });
    let row = format!("one\tpixels\tmismatch\tmax=2 sum=12 samples=8\t{LINK}\n");
    let report = run(&wrong, &row);
    assert!(report.passed(), "{}", report.render());
    assert!(report
        .render()
        .contains(&format!("max=2 sum=12 samples=8\tknown {LINK}")));

    // Without the row, or with another verdict expected, the run fails.
    let report = run(&wrong, "");
    assert!(!report.passed());
    assert!(report
        .render()
        .contains("one\tpixels\tmismatch\tmax=2 sum=12 samples=8\tFAIL\n"));
    let report = run(&wrong, &format!("one\tpixels\tcrash\t-\t{LINK}\n"));
    assert!(!report.passed());
    assert!(report.stale.is_empty());

    // A worse failure behind the row is reported: each number is a ceiling.
    for (ceiling, covered) in [
        ("max=2 sum=12 samples=8", true),
        ("max=3 sum=12 samples=8", false),
        ("max=2 sum=13 samples=8", false),
        // The same numbers under another name are another measurement.
        ("max=2 sum=12 pixels=8", false),
        ("max=1 sum=12 samples=8", false),
        ("max=2 sum=11 samples=8", false),
        ("max=2 sum=12", false),
        ("-", false),
    ] {
        let report = run(
            &wrong,
            &format!("one\tpixels\tmismatch\t{ceiling}\t{LINK}\n"),
        );
        assert_eq!(report.passed(), covered, "{ceiling}");
        assert!(report.stale.is_empty());
    }
    // The same detail under another verdict is another failure.
    let other = format!("one\tpixels\tfalse-refusal\tmax=2 sum=12 samples=8\t{LINK}\n");
    let report = run(&wrong, &other);
    assert!(!report.passed());
    assert_eq!(report.unexpected().count(), 1);
    assert!(report.loose.is_empty());
    // A ceiling above what happens must be brought down to it.
    let high = format!("one\tpixels\tmismatch\tmax=3 sum=12 samples=8\t{LINK}\n");
    let report = run(&wrong, &high);
    assert!(!report.passed());
    assert_eq!(report.unexpected().count(), 0);
    assert!(report
        .render()
        .contains("one\tpixels\tstale known row: tighten its detail to max=2 sum=12 samples=8\n"));
    assert!(report.render().contains("stale=1 result=FAIL"));
    // A live tool is not the decoder the ceiling was measured against: the
    // same smaller number passes, a larger one still fails, and prefix
    // ceilings, which do not involve the reference, are still tightened.
    let live = Fixed::new(Ok(Reference::Image(grey(2, 1, 7))));
    let run_live = |codec: &Scripted, row: &str| {
        let list = KnownList::parse(row.as_bytes()).unwrap();
        let limits = RunLimits::default();
        check_corpus(&manifest, &store, &[codec], &live, &list, limits)
    };
    let report = run_live(&wrong, &high);
    assert!(report.passed(), "{}", report.render());
    assert!(report.loose.is_empty());
    let low = format!("one\tpixels\tmismatch\tmax=1 sum=12 samples=8\t{LINK}\n");
    assert!(!run_live(&wrong, &low).passed());
    let accepting = Scripted::new(|_, b| clean(grey(2, 1, if b == b"IN" { 7 } else { 8 })));
    let row = format!("one\tprefix\tfalse-accept\tbad=3 max=1 sum=12\t{LINK}\n");
    let report = run_live(&accepting, &row);
    assert!(!report.passed());
    assert_eq!(report.loose.len(), 1);

    // With a longer step fewer prefixes are tried, so nothing is asked.
    let coarse = RunLimits {
        prefix_step: 2,
        ..RunLimits::default()
    };
    let list = KnownList::parse(high.as_bytes()).unwrap();
    let report = check_corpus(&manifest, &store, &[&wrong], &reference, &list, coarse);
    assert!(report.passed(), "{}", report.render());
    // A refusal is pinned by its message.
    let refuses =
        Scripted::new(|_, b| Err(Refusal::new(if b == b"IN" { "new bug" } else { "cut" })));
    for (message, covered) in [("new bug", true), ("old bug", false)] {
        let row = format!("one\tpixels\tfalse-refusal\t{message}\t{LINK}\n");
        assert_eq!(run(&refuses, &row).passed(), covered, "{message}");
    }
    // A known accepted prefix does not excuse more of them.
    let accepts = Scripted::new(|_, b| clean(grey(2, 1, if b == b"IN" { 7 } else { 8 })));
    for (bad, covered) in [(3, false), (2, true), (1, false)] {
        let row = format!("one\tprefix\tfalse-accept\tbad={bad} max=1 sum=12\t{LINK}\n");
        assert_eq!(run(&accepts, &row).passed(), covered, "{bad}");
    }

    // A fixed decoder makes the row stale; so does a row for no case.
    let right = Scripted::new(|_, b| {
        if b == b"IN" {
            clean(grey(2, 1, 7))
        } else {
            Err(Refusal::new("cut"))
        }
    });
    let report = run(&right, &format!("{row}gone\tpixels\tmismatch\t-\t{LINK}\n"));
    assert!(!report.passed());
    assert_eq!(report.stale.len(), 2);
    assert!(report.render().contains("stale known row"));
}

#[test]
fn a_run_that_cannot_check_is_not_a_pass() {
    let (store, manifest) = one_case();
    let reference = Fixed::new(Ok(Reference::Damaged));
    let limits = RunLimits::default();
    let none = KnownList::default();
    // No codec for the format.
    let report = check_corpus(&manifest, &store, &[], &reference, &none, limits);
    assert!(!report.passed());
    assert_eq!(report.outcomes[0].verdict, Verdict::Inconclusive);
    // No cases at all.
    let empty = gallery_corpus::Manifest::parse(b"", &Default::default()).unwrap();
    assert!(!check_corpus(&empty, &store, &[], &reference, &none, limits).passed());
    // Details for damaged and panicking runs.
    let ok = Scripted::new(|_, _| clean(grey(2, 1, 7)));
    let report = check_corpus(&manifest, &store, &[&ok], &reference, &none, limits);
    assert_eq!(report.outcomes[0].detail, "reference reports damage");
    assert_eq!(report.outcomes[0].verdict, Verdict::Inconclusive);
    let panics = Scripted::new(|_, _| panic!("boom"));
    let report = check_corpus(&manifest, &store, &[&panics], &reference, &none, limits);
    assert_eq!(report.outcomes[0].detail, "panic");
    let short = Scripted::new(|_, _| clean(grey(1, 1, 7)));
    let good = CommittedReference::new(&store, 64, 4);
    let report = check_corpus(&manifest, &store, &[&short], &good, &none, limits);
    assert_eq!(report.outcomes[0].detail, "Size");
    // A twin that cannot be read.
    let line = format!(
        "one\tgif\tin\t{0}\tref\t{0}\t2\t1\tyes\t-\ntwo\tgif\tin\t{0}\tref\t{0}\t2\t1\tyes\tone\n",
        coding_adventures_sha256::sha256_hex(b"IN")
    );
    let twins = gallery_corpus::Manifest::parse(line.as_bytes(), &Default::default()).unwrap();
    let flaky = support::FaultStore {
        inner: store.clone(),
        calls: Default::default(),
        at: 2,
        error: Some(StoreError::Io),
    };
    let report = check_corpus(&twins, &flaky, &[&ok], &reference, &none, limits);
    assert_eq!(
        report.outcomes.last().unwrap().detail,
        "twin unreadable or changed"
    );
}

#[test]
fn the_reader_refuses_a_bitmap_over_the_limit_and_a_header_that_runs_on() {
    assert_eq!(pnm::parse(b"P4 8 2\n\0\0", 15), Err(PnmError::Size));
    let header = b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR";
    for tail in [&b""[..], b" \0\0\0\0"] {
        let file = [&header[..], tail].concat();
        assert_eq!(pnm::parse(&file, 1), Err(PnmError::Header));
    }
}

#[test]
fn an_accepted_prefix_of_another_size_counts_as_the_largest_difference() {
    let codec = Scripted::new(|_, b| clean(grey(if b.len() == 2 { 1 } else { 2 }, 1, 0)));
    let finding = prefixes(&codec, b"ab", 1);
    assert_eq!(
        (finding.verdict, finding.detail()),
        (Verdict::FalseAccept, "bad=2 max=255 sum=0".to_string())
    );
}

/// Every cell for a file nobody has vouched for, whatever its headers suggest
/// about support.
#[test]
fn a_file_of_unknown_validity_is_judged_by_what_both_decoders_say() {
    let image = grey(2, 1, 7);
    let ok = |value, damaged| {
        Attempt::Ok(Decoded {
            image: grey(2, 1, value),
            damaged,
        })
    };
    let refused = Attempt::Refused(Refusal::new("no"));
    let nothing = Ok(Reference::Damaged);
    let picture = Ok(Reference::DamagedImage(image.clone()));
    let good = Ok(Reference::Image(image));
    let t = tolerance_for(Format::Gif);
    for supported in [true, false] {
        for (attempt, reference, expected) in [
            (refused.clone(), &nothing, Verdict::Rejected),
            (refused.clone(), &picture, Verdict::Rejected),
            (ok(7, false), &nothing, Verdict::FalseAccept),
            (ok(7, true), &nothing, Verdict::Rejected),
            (ok(7, false), &picture, Verdict::FalseAccept),
            (ok(7, true), &picture, Verdict::Rejected),
            (ok(9, false), &picture, Verdict::Mismatch),
            (ok(9, true), &picture, Verdict::Mismatch),
            (Attempt::Panicked, &picture, Verdict::Crash),
            // A sound reference is judged as ever.
            (ok(7, false), &good, Verdict::Match),
            (ok(9, false), &good, Verdict::Mismatch),
        ] {
            let got = judge(supported, Validity::Unknown, &attempt, reference, t, 100);
            assert_eq!(got, expected, "{supported} {attempt:?} {reference:?}");
        }
    }
    // Known valid and supported: the reference is at fault, picture or not.
    for attempt in [ok(7, true), ok(7, false), refused.clone()] {
        let got = judge(true, Validity::Known, &attempt, &picture, t, 100);
        assert_eq!(got, Verdict::Inconclusive);
    }
    // Known and unsupported keeps the old rule: no pixel comparison.
    for (attempt, expected) in [
        (ok(9, true), Verdict::Rejected),
        (ok(9, false), Verdict::FalseAccept),
        (refused, Verdict::Rejected),
    ] {
        let got = judge(false, Validity::Known, &attempt, &picture, t, 100);
        assert_eq!(got, expected);
    }
}

#[test]
fn a_silent_accept_of_damaged_input_is_reported_as_such() {
    let (store, manifest) = one_case();
    let mut case = manifest.cases()[0].clone();
    case.validity = Validity::Unknown;
    let codec = Scripted::new(|_, _| clean(grey(2, 1, 7)));
    for answer in [Reference::Damaged, Reference::DamagedImage(grey(2, 1, 7))] {
        let reference = Fixed::new(Ok(answer));
        let outcomes = check_case(
            &case,
            &manifest,
            &store,
            &[&codec],
            &reference,
            &KnownList::default(),
            RunLimits::default(),
        );
        assert_eq!(outcomes[0].verdict, Verdict::FalseAccept);
        assert_eq!(outcomes[0].detail, "silent accept of damaged input");
    }
}
