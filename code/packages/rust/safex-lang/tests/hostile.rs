//! MH2: hostile source. Nothing here may panic, overflow the stack or take
//! unbounded time; every refusal is a diagnostic with a span inside the source.

#[path = "support/meter.rs"]
mod meter;
mod support;
#[path = "support/work.rs"]
mod work;

use safex_lang::{
    compile, explain, parse, parse_bytes, Code, Diagnostics, Options, Parameters, SourceLimits,
    MAX_NESTING,
};
use support::Rng;

/// The most bytes one large flat source may make `parse`, `compile` and
/// `explain` ask for. The most any takes is about 310 MB. The work is metered
/// and not timed: a loaded machine is not a defect.
const WORK: u64 = 768 << 20;

fn limits() -> SourceLimits {
    SourceLimits::default()
}

fn well_formed(e: &Diagnostics, len: usize) {
    assert!(!e.0.is_empty());
    for d in &e.0 {
        assert!(
            d.span.start <= d.span.end && d.span.end <= len,
            "{d:?} in {len} bytes"
        );
        assert!(
            d.message.len() < 2000,
            "unbounded message: {}",
            d.message.len()
        );
    }
}

/// Parse, compile and explain; whatever happens must be orderly, and within
/// the step bound.
fn everything(source: &str) {
    work::counted("everything", source.len(), || unbounded(source));
}

fn unbounded(source: &str) {
    let options = Options::default();
    match parse(source, &limits()) {
        Ok(file) => {
            let _ = safex_lang::print::file(&file);
        }
        Err(e) => well_formed(&e, source.len()),
    }
    // The entry point for bytes a host has not decoded.
    if let Err(e) = parse_bytes(source.as_bytes(), &limits()) {
        well_formed(&e, source.len());
    }
    if let Err(e) = compile(source, None, &Parameters::new(), &options) {
        well_formed(&e, source.len());
        for d in &e.0 {
            let _ = d.render(source);
        }
    }
    if let Err(e) = explain(source, &Parameters::new(), &options) {
        well_formed(&e, source.len());
    }
}

/// Run on a thread with a known, ordinary stack, in whatever profile.
fn on_a_small_stack(work: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(work)
        .expect("thread")
        .join()
        .expect("no panic");
}

/// Sources that nest `depth` deep, one per construct that can.
fn nested(depth: usize) -> Vec<(&'static str, String)> {
    let head = "pattern p:\n    whole text\n    ";
    let chain = |prefix: &str| format!("{head}{}digit\n", prefix.repeat(depth));
    let parens = format!("{head}{}digit{}\n", "(".repeat(depth), ")".repeat(depth));
    let blocks = {
        // The pattern body is the first indentation and does not count.
        let mut s = String::from("pattern p:\n    whole text\n");
        for i in 0..depth {
            s.push_str(&format!("{}all of:\n", "    ".repeat(i + 1)));
        }
        s.push_str(&format!("{}digit\n", "    ".repeat(depth + 1)));
        s
    };
    vec![
        ("parentheses", parens),
        ("blocks", blocks),
        ("optional", chain("optional ")),
        ("counts", chain("exactly 1 of ")),
        ("after", chain("after ")),
        ("capture", chain("capture x: ")),
        (
            "at least as many",
            format!(
                "{head}{}digit{}\n",
                "at least as many ".repeat(depth),
                " as x".repeat(depth)
            ),
        ),
        (
            "nested",
            chain("nested \"(\" and \")\", at most 1 deep, containing "),
        ),
        ("wrapped", chain("optionally wrapped in \"a\" and \"b\": ")),
    ]
}

#[test]
fn nesting_at_the_limit_parses_and_one_more_is_refused() {
    work::watched(|| {
        on_a_small_stack(|| {
            for (what, source) in nested(MAX_NESTING) {
                let parsed = parse(&source, &limits());
                assert!(parsed.is_ok(), "{what} at the limit: {parsed:?}");
                everything(&source);
            }
            for (what, source) in nested(MAX_NESTING + 1) {
                let e = parse(&source, &limits()).expect_err(what);
                assert_eq!(e.codes(), [Code::TooComplex], "{what}");
            }
            // Far past it, and unfinished: refused by the same count, not by a crash.
            for (what, source) in nested(5000) {
                let e = parse(&source, &limits()).expect_err(what);
                assert!(
                    matches!(e.0[0].code, Code::TooComplex | Code::SourceTooLarge),
                    "{what}: {e}"
                );
            }
            let open = "(".repeat(16_000);
            everything(&format!("pattern p:\n    whole text\n    {open}"));
        });
    });
}

#[test]
fn mixed_nesting_is_counted_together() {
    work::watched(|| {
        on_a_small_stack(|| {
            let mut rng = Rng::new(7);
            for _ in 0..3000 {
                let mut open = String::new();
                let mut close = String::new();
                for _ in 0..rng.below(2 * MAX_NESTING) {
                    match rng.below(5) {
                        0 => {
                            open.push('(');
                            close.insert(0, ')');
                        }
                        1 => open.push_str("optional "),
                        2 => open.push_str("capture x: "),
                        3 => open.push_str("between 1 and 2 of "),
                        _ => {
                            open.push_str("(\"a\", ");
                            close.insert(0, ')');
                        }
                    }
                }
                everything(&format!(
                    "pattern p:\n    whole text\n    {open}digit{close}\n"
                ));
            }
        });
    });
}

#[test]
fn a_configuration_cannot_raise_the_ceiling() {
    work::watched(|| {
        let generous = SourceLimits {
            max_source_bytes: usize::MAX,
            max_tokens: usize::MAX,
            max_nesting: usize::MAX,
        };
        for (what, source) in nested(MAX_NESTING + 1) {
            let e = parse(&source, &generous).expect_err(what);
            assert_eq!(e.codes(), [Code::TooComplex], "{what}");
        }
        let huge = "#".repeat(safex_lang::front::MAX_SOURCE_CEILING + 1);
        assert_eq!(
            parse(&huge, &generous).unwrap_err().codes(),
            [Code::SourceTooLarge]
        );
    });
}

#[test]
fn large_flat_sources_finish() {
    work::watched(|| {
        let head = "pattern p:\n    whole text\n    ";
        let big = |n: usize, piece: &str, sep: &str| vec![piece; n].join(sep);
        let cases = [
            (
                "a huge literal",
                format!("{head}\"{}\"\n", "a".repeat(60_000)),
            ),
            (
                "a huge number",
                format!("{head}exactly {} of digit\n", "9".repeat(60_000)),
            ),
            (
                "a huge name",
                format!("{head}capture {}: digit\n", "n".repeat(60_000)),
            ),
            (
                "a huge comment",
                format!("{head}digit # {}\n", "c".repeat(60_000)),
            ),
            (
                "a huge one of",
                format!("{head}one of {}\n", big(5000, "\"a\"", ", ")),
            ),
            (
                "a long or",
                format!("{head}{}\n", big(4000, "digit", " or ")),
            ),
            (
                "a long except",
                format!("{head}letter{}\n", " except digit".repeat(3000)),
            ),
            (
                "a long either",
                format!("{head}either {}\n", big(3000, "\"a\"", " or ")),
            ),
            (
                "many steps",
                format!("{head}{}\n", big(3000, "\"a\"", ", ")),
            ),
            (
                "many stops",
                format!(
                    "{head}text up to and including one of {}\n",
                    (0..3000)
                        .map(|i| format!("\"<{i}>\""))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ),
            (
                "many captures",
                format!(
                    "{head}{}\n",
                    (0..1500)
                        .map(|i| format!("capture c{i}: \"a\""))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ),
            (
                "many patterns",
                "pattern p:\n    whole text\n    digit\n".repeat(800),
            ),
            ("many parameters", "parameter a\n".repeat(4000)),
            (
                "copies of copies",
                format!(
                    "{head}{}(digit, \",\"), repeated, separated by \";\"\n",
                    "optionally wrapped in \"a\" and \"b\": ".repeat(MAX_NESTING - 2)
                ),
            ),
            (
                "separated in separated",
                format!(
                    "{head}{}digit{}\n",
                    "(".repeat(MAX_NESTING),
                    ", repeated, separated by \",\")".repeat(MAX_NESTING)
                ),
            ),
            (
                "big counts",
                format!("{head}{}digit\n", "exactly 100000 of ".repeat(20)),
            ),
            (
                "blank lines",
                format!("{head}digit\n{}", "\n".repeat(60_000)),
            ),
            (
                "many errors",
                format!("{head}{}\n", big(3000, "one of \"ab\"", ", ")),
            ),
            ("many bad characters", "\u{202e}".repeat(20_000)),
        ];
        for (what, source) in cases {
            let asked = meter::asked(|| everything(&source));
            println!("{what}: {} bytes, {asked} bytes allocated", source.len());
            assert!(asked < WORK, "{what}: {asked} bytes allocated");
        }
    });
}

const SAMPLE: &str = "parameter sep
# a sample that uses most of the language: é
pattern p:
    each line
    \"#\", optional spaces, \"@\" ignoring case
    capture name: at least 1 of ascii letter or digit or \"_\"
    either:
        end of line
    or:
        spaces
        capture value: rest of line, trimmed
    not after from \"a\" to \"z\"
    (the text of sep, text up to and including one of \"x\", \"\\u{3b}\")
    nested \"(\" and \")\", at most 5 deep, containing digits
    letters as a whole word, where word characters are letter, repeated, separated by \",\"
";

#[test]
fn every_truncation_and_every_single_byte_change_is_orderly() {
    work::watched(|| {
        assert!(
            parse(SAMPLE, &limits()).is_ok(),
            "{:?}",
            parse(SAMPLE, &limits())
        );
        let bytes = SAMPLE.as_bytes();
        let (mut parsed, mut refused) = (0, 0);
        for cut in 0..=bytes.len() {
            match parse_bytes(&bytes[..cut], &limits()) {
                Ok(_) => parsed += 1,
                Err(e) => {
                    refused += 1;
                    well_formed(&e, cut + 1);
                }
            }
            if let Some(prefix) = SAMPLE.get(..cut) {
                everything(prefix);
            }
        }
        println!("truncations: {parsed} parse, {refused} refused");
        // Delete, replace and insert at every offset.
        let insertions: &[u8] = b"\"\\():,#\n\t\r \x00\x80\xff";
        let mut changes = 0;
        for at in 0..bytes.len() {
            let mut variants = vec![[&bytes[..at], &bytes[at + 1..]].concat()];
            for &b in insertions {
                let mut replaced = bytes.to_vec();
                replaced[at] = b;
                variants.push(replaced);
                variants.push([&bytes[..at], &[b], &bytes[at..]].concat());
            }
            for v in variants {
                changes += 1;
                if let Err(e) = parse_bytes(&v, &limits()) {
                    well_formed(&e, v.len() + 1);
                } else if let Ok(text) = std::str::from_utf8(&v) {
                    if changes % 37 == 0 {
                        everything(text);
                    }
                }
            }
        }
        println!("single byte changes: {changes}");
    });
}

#[test]
fn token_soup_is_orderly() {
    work::watched(|| {
        const WORDS: &[&str] = &[
            "pattern",
            "p",
            ":",
            "\n",
            "\n    ",
            "\n        ",
            "whole text",
            "each line",
            "either",
            "or",
            "all of",
            "optional",
            "capture",
            "x",
            "exactly",
            "1",
            "of",
            "digit",
            "letter",
            "one",
            "\"a\"",
            "\"\"",
            ",",
            "(",
            ")",
            "except",
            "as",
            "a",
            "word",
            "where",
            "separated by",
            "repeated",
            "the",
            "same",
            "text",
            "up",
            "to",
            "and",
            "including",
            "after",
            "not",
            "nested",
            "wrapped in",
            "optionally",
            "count",
            "trimmed",
            "ignoring case",
            "Unicode",
            "line break",
            "rest of",
            "parameter",
            "from",
            "#",
        ];
        let mut rng = Rng::new(11);
        for _ in 0..20_000 {
            let mut source = String::from(if rng.chance(80) {
                "pattern p:\n    whole text\n    "
            } else {
                ""
            });
            for _ in 0..rng.below(25) {
                source.push_str(rng.pick(WORDS));
                if rng.chance(85) {
                    source.push(' ');
                }
            }
            everything(&source);
        }
    });
}
