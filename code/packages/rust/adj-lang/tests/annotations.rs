//! Author annotations (ADJ-ANNOTATIONS), from source text to the knowledge base.
//!
//! The rule under test is one sentence: an author may attach data to a clause,
//! ADJ carries it unchanged, and **nothing in the language reads it**. These
//! tests cover the carrying, the bounds, and the errors. The other half of the
//! rule (deleting every annotation changes no answer) is tested end to end in
//! `adj-lang-cli`, where answers are visible.

use std::collections::BTreeMap;

use adj_lang::{compile, AnnotationBound, CompileError, LowerError, LoweredProgram};
use logic_core::{atom, compound};
use logic_engine::RuleId;

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn lowered(src: &str) -> LoweredProgram {
    compile(src).unwrap_or_else(|e| panic!("{e:?}\n{src}"))
}

fn lower_error(src: &str) -> LowerError {
    match compile(src) {
        Err(CompileError::Lower(e)) => e,
        other => panic!("expected a lowering error, got {other:?}"),
    }
}

/// The annotations on the prior of `p`, after writing `tail` on its clause.
fn prior_annotations(tail: &str) -> BTreeMap<String, String> {
    lowered(&format!("prior 0.5 for p {tail}"))
        .kb
        .prior_for(&atom("p"))
        .expect("prior")
        .provenance
        .annotations
        .clone()
}

#[test]
fn every_value_form_is_carried_as_text() {
    assert_eq!(
        prior_annotations(
            "@draft @reviewed_by(\"A. B.\") @grade(2) @low(-0.50) @word(inferred) @er::grade(x)"
        ),
        map(&[
            ("draft", "true"),
            ("er::grade", "x"),
            ("grade", "2"),
            ("low", "-0.50"),
            ("reviewed_by", "A. B."),
            ("word", "inferred"),
        ])
    );
}

/// The language has a handful of reserved words. None of them may be refused as
/// a key or a bare value, or `@trust` itself would not parse.
#[test]
fn reserved_words_are_ordinary_keys_and_values() {
    for word in [
        "prior",
        "for",
        "contributes",
        "from",
        "to",
        "interacts",
        "when",
        "and",
        "observe",
        "uncertain",
        "source",
        "trust",
        "locator",
        "cites",
        "consensus",
        "authoritative",
        "empirical",
        "inferred",
        "unattributed",
    ] {
        assert_eq!(
            prior_annotations(&format!("@{word}({word})")),
            map(&[(word, word)]),
            "{word}"
        );
        // A quoted word is the word, without its quotes.
        assert_eq!(
            prior_annotations(&format!("@k(\"{word}\")")),
            map(&[("k", word)])
        );
    }
}

#[test]
fn trust_is_sugar_for_one_annotation_and_accepts_any_identifier() {
    assert_eq!(
        prior_annotations("source \"s\" trust made_up_tier"),
        map(&[("trust", "made_up_tier")])
    );
    assert_eq!(
        prior_annotations("@trust(made_up_tier)"),
        prior_annotations("trust made_up_tier")
    );
}

#[test]
fn there_is_no_default_annotation() {
    assert!(prior_annotations("source \"s\"").is_empty());
    assert!(prior_annotations("").is_empty());
}

#[test]
fn a_key_written_twice_is_an_error_in_any_spelling() {
    for tail in [
        "trust a trust b",
        "trust a @trust(a)",
        "@trust(a) @trust(b)",
    ] {
        assert_eq!(
            lower_error(&format!("prior 0.5 for p {tail}")),
            LowerError::DuplicateAnnotation {
                name: "trust".into()
            },
            "{tail}"
        );
    }
    assert_eq!(
        lower_error("prior 0.5 for p @a::b @a::b(2)"),
        LowerError::DuplicateAnnotation {
            name: "a::b".into()
        }
    );
}

#[test]
fn every_clause_kind_carries_its_annotations() {
    let l = lowered(
        r#"
        prior 0.5 for h @k(prior)
        contributes 2.0 from e to h @k(contributes)
        interacts 1.5 when a and b for h @k(interacts)
        uncertain { a, b } for h @k(uncertain)
        observe e @k(observe)
        relate part_of(cusp, tooth) @k(relate)
        rule { head: d($X) when: part_of($X, tooth) @k(rule) }
        table t { columns x row (one) source "s" @k(table) }
        "#,
    );
    let h = atom("h");
    let got = |m: &BTreeMap<String, String>, want: &str| assert_eq!(m, &map(&[("k", want)]));
    got(&l.kb.prior_for(&h).unwrap().provenance.annotations, "prior");
    got(
        &l.kb.contributions_for(&h)[0].provenance.annotations,
        "contributes",
    );
    got(
        &l.kb.joint_contributions_for(&h)[0].provenance.annotations,
        "interacts",
    );
    got(
        &l.kb.uncertainty_markers_for(&h)[0].provenance.annotations,
        "uncertain",
    );
    let facts = |term| {
        l.kb.all_facts()
            .into_iter()
            .find(|f| f.term == term)
            .unwrap()
    };
    got(&facts(atom("e")).provenance.annotations, "observe");
    got(
        &facts(compound("part_of", vec![atom("cusp"), atom("tooth")]))
            .provenance
            .annotations,
        "relate",
    );
    got(
        &facts(compound("t", vec![atom("one")]))
            .provenance
            .annotations,
        "table",
    );
    got(
        &l.kb
            .find_rule_by_id(RuleId(0))
            .unwrap()
            .provenance
            .annotations,
        "rule",
    );
}

/// The one inheritance rule: a row's block overrides its table key by key.
#[test]
fn a_row_block_overrides_the_table_key_by_key() {
    let l = lowered(
        r#"
        table planet_type {
            columns planet, kind
            row (mars, rocky)
            row (mercury, rocky) { @trust(inferred) @note("combined") }
            source "s"
            @trust(authoritative) @checked("2026-12-22")
        }
        "#,
    );
    let row = |name: &str| {
        l.kb.all_facts()
            .into_iter()
            .find(|f| f.term == compound("planet_type", vec![atom(name), atom("rocky")]))
            .unwrap()
            .provenance
            .annotations
            .clone()
    };
    assert_eq!(
        row("mars"),
        map(&[("checked", "2026-12-22"), ("trust", "authoritative")])
    );
    assert_eq!(
        row("mercury"),
        map(&[
            ("checked", "2026-12-22"),
            ("note", "combined"),
            ("trust", "inferred")
        ])
    );
    // A repeat inside ONE block is still a mistake, not an override.
    assert_eq!(
        lower_error("table t { columns x row (a) { @k @k } source \"s\" }"),
        LowerError::DuplicateAnnotation { name: "k".into() }
    );
}

#[test]
fn the_premise_slot_accepts_any_identifier_and_is_the_kind_annotation() {
    let l = lowered(
        r#"
        argument fatigue {
            premise a1 : observed_by_me shows(surface, marks) source "s" @trust(inferred)
            infer s1 : because conclude failed(axle) from a1 source "w" @by("x")
        }
        "#,
    );
    let premise =
        l.kb.all_facts()
            .into_iter()
            .find(|f| f.term == compound("shows", vec![atom("surface"), atom("marks")]))
            .unwrap();
    assert_eq!(
        premise.provenance.annotations,
        map(&[("kind", "observed_by_me"), ("trust", "inferred")])
    );
    // Nothing flows from a premise to the conclusion.
    assert_eq!(
        l.kb.find_rule_by_id(RuleId(0))
            .unwrap()
            .provenance
            .annotations,
        map(&[("by", "x")])
    );
    assert_eq!(
        lower_error("argument a { premise p : inferred q source \"s\" @kind(other) }"),
        LowerError::DuplicateAnnotation {
            name: "kind".into()
        }
    );
}

fn bound(bound: AnnotationBound) -> LowerError {
    LowerError::AnnotationBound { bound }
}

#[test]
fn key_and_value_length_bounds_admit_the_limit_and_refuse_one_more() {
    #[allow(clippy::result_large_err)] // the compiler's own error type
    let prior = |ann: String| compile(&format!("prior 0.5 for p {ann}"));
    let key = "k".repeat(64);
    assert!(prior(format!("@{key}")).is_ok());
    assert_eq!(
        lower_error(&format!("prior 0.5 for p @{key}k")),
        bound(AnnotationBound::KeyBytes)
    );
    // The qualified form counts as a whole: 31 + 2 + 31 = 64.
    let half = "k".repeat(31);
    assert!(prior(format!("@{half}::{half}")).is_ok());
    assert_eq!(
        lower_error(&format!("prior 0.5 for p @{half}::{half}k")),
        bound(AnnotationBound::KeyBytes)
    );
    let value = "v".repeat(4096);
    assert!(prior(format!("@k(\"{value}\")")).is_ok());
    assert_eq!(
        lower_error(&format!("prior 0.5 for p @k(\"{value}v\")")),
        bound(AnnotationBound::ValueBytes)
    );
}

#[test]
fn the_per_element_bound_counts_what_a_row_inherits() {
    let many = |n: usize| (0..n).map(|i| format!("@k{i} ")).collect::<String>();
    assert!(compile(&format!("prior 0.5 for p {}", many(32))).is_ok());
    assert_eq!(
        lower_error(&format!("prior 0.5 for p {}", many(33))),
        bound(AnnotationBound::PerElement)
    );
    // 32 from the table is fine; a row adding one new key is one too many.
    let table = |row: &str| {
        format!(
            "table t {{ columns x row (a) {{ {row} }} source \"s\" {} }}",
            many(32)
        )
    };
    assert!(compile(&table("@k0(other)")).is_ok());
    assert_eq!(
        lower_error(&table("@extra")),
        bound(AnnotationBound::PerElement)
    );
}

/// A small file must not expand without limit: every row's copy of the table's
/// map is charged, and so is every formula application.
#[test]
fn the_program_bound_is_charged_after_rows_and_formula_applications() {
    let heavy: String = (0..32)
        .map(|i| format!("@k{i}(\"{}\") ", "v".repeat(4096)))
        .collect();
    // About 128 KiB per copy, so 16 MiB is passed after some 128 copies.
    let table = |rows: usize| {
        let rows: String = (0..rows).map(|i| format!("row ({i}) ")).collect();
        format!("table t {{ columns x {rows} source \"s\" {heavy} }}")
    };
    assert!(compile(&table(100)).is_ok());
    assert_eq!(
        lower_error(&table(200)),
        bound(AnnotationBound::ProgramBytes)
    );

    let applications = |n: usize| {
        let lets: String = (0..n).map(|i| format!("let a{i} = f(2) ")).collect();
        format!("formulabook b {{ formula f(x) = x + 1 source \"s\" {heavy} }} {lets}")
    };
    assert!(compile(&applications(10)).is_ok());
    assert_eq!(
        lower_error(&applications(200)),
        bound(AnnotationBound::ProgramBytes)
    );
}

#[test]
fn a_bound_error_never_repeats_the_authors_text() {
    let secret = "SECRET".repeat(1000);
    let shown = format!(
        "{:?}",
        lower_error(&format!("prior 0.5 for p @k(\"{secret}\")"))
    );
    assert!(!shown.contains("SECRET"), "{shown}");
}

#[test]
fn hostile_values_are_stored_as_written() {
    // The bidi override is built from its code point: a literal one in this
    // file would reorder the source a reviewer reads.
    let bidi = '\u{202e}';
    let got = prior_annotations(&format!(r#"@k("a\"b\\c\nd{bidi}e) @trust(authoritative")"#));
    assert_eq!(
        got,
        map(&[(
            "k",
            format!("a\"b\\c\nd{bidi}e) @trust(authoritative").as_str()
        )])
    );
}

#[test]
fn a_block_annotation_is_not_yet_accepted() {
    // Where a block's annotations appear in output is not yet decided, so the
    // syntax is refused rather than parsed and dropped.
    for src in [
        "rulebook r @owner(\"x\") { }",
        "argument a @status(draft) { }",
    ] {
        assert!(matches!(compile(src), Err(CompileError::Parse(_))), "{src}");
    }
}

/// `source` and `locator` are single-valued wherever they are written: once
/// in an element's envelope, and once in a row's override block. `quote` is
/// single-valued on an element. A second one is a mistake to report, never a
/// silent last-wins.
#[test]
fn a_repeated_envelope_field_is_refused() {
    let hash = "15094eaf31481fdd3e39b0d9b394bd5fec80f8b8a2f7b07b885d6b188fe32dd7";
    let quote = format!("quote \"q\" at 0 snapshot \"{hash}\"");
    let dup = |name: &str| LowerError::DuplicateAnnotation { name: name.into() };
    for (name, field) in [("source", "source \"s\""), ("locator", "locator \"l\"")] {
        assert_eq!(
            lower_error(&format!("prior 0.5 for p {field} {field}")),
            dup(name)
        );
        let table = format!("table t {{ columns x row (a) {{ {field} {field} }} source \"s\" }}");
        assert_eq!(lower_error(&table), dup(name));
    }
    assert_eq!(
        lower_error(&format!("prior 0.5 for p {quote} {quote}")),
        dup("quote")
    );
}

/// Every binding that depends on an abstained one carries a copy of its
/// provenance, annotations included. Those copies count against the program
/// bound, so a few hundred lines cannot multiply one formula's block into
/// gigabytes.
#[test]
fn copies_of_an_abstention_are_charged_to_the_program_bound() {
    let value = "v".repeat(4096);
    let block: String = (0..32).map(|i| format!("@k{i}(\"{value}\") ")).collect();
    let program = |dependents: usize| {
        let lets: String = (0..dependents)
            .map(|i| format!("let a{i} = bad + 1\n"))
            .collect();
        format!(
            "formulabook g {{ formula f(x) = x requires nonzero(x) source \"s\" {block} }}\n\
             observe z(0)\nlet bad = f(z)\n{lets}"
        )
    };
    assert!(compile(&program(2)).is_ok());
    assert_eq!(
        lower_error(&program(200)),
        bound(AnnotationBound::ProgramBytes)
    );
}
