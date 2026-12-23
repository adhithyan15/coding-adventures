//! Worked examples of the specified behaviour.

use safex_vm::ir::{LineFamily, PositionKind};
use safex_vm::{
    AmbiguityAnalysis, CheckedPattern, Extent, Ir, Limits, MatchError, NodeId, Operation,
    TemplatePart,
};

fn build(extent: Extent, f: impl FnOnce(&mut Ir) -> NodeId) -> CheckedPattern {
    let mut ir = Ir::new();
    let root = f(&mut ir);
    CheckedPattern::compile(&ir.finish(root, extent), Limits::default()).expect("valid")
}

fn spans(p: &CheckedPattern, text: &str) -> Vec<(usize, usize)> {
    p.find_all(text)
        .expect("runs")
        .into_iter()
        .map(|m| (m.span.start, m.span.end))
        .collect()
}

#[test]
fn longest_wins_whatever_the_branch_order() {
    for (first, second) in [("a", "ab"), ("ab", "a")] {
        let p = build(Extent::Search, |ir| {
            let x = ir.literal(first);
            let y = ir.literal(second);
            ir.choice(&[x, y])
        });
        assert_eq!(p.find("zab").unwrap().unwrap().span, 1..3);
    }
}

#[test]
fn a_later_start_that_matches_first_does_not_end_the_search() {
    let p = build(Extent::Search, |ir| {
        let long = ir.literal("abcd");
        let short = ir.literal("bc");
        ir.choice(&[long, short])
    });
    assert_eq!(p.find("abcd").unwrap().unwrap().span, 0..4);
    assert_eq!(p.find("abcx").unwrap().unwrap().span, 1..3);
}

#[test]
fn whole_text_is_part_of_the_program_not_a_filter() {
    let p = build(Extent::WholeText, |ir| {
        let x = ir.literal("a");
        let y = ir.literal("ab");
        ir.choice(&[x, y])
    });
    assert_eq!(p.is_match("ab"), Ok(true));
    assert_eq!(p.is_match("abc"), Ok(false));
}

#[test]
fn empty_matches_advance_and_adjacent_ones_are_skipped() {
    let p = build(Extent::Search, |ir| {
        let a = ir.literal("a");
        ir.repeat(a, 0, None)
    });
    assert_eq!(spans(&p, "baaac"), [(0, 0), (1, 4), (5, 5)]);
    let dash = [TemplatePart::Literal("-".into())];
    assert_eq!(p.replace("baaac", &dash).unwrap(), "-b-c-");
    // Offsets are bytes, and the advance is one scalar, not one byte.
    assert_eq!(spans(&p, "é€"), [(0, 0), (2, 2), (5, 5)]);
}

#[test]
fn split_and_replace_with_named_captures() {
    // whole idea: key=value pairs found anywhere
    let p = build(Extent::Search, |ir| {
        let letters = ir.set(&[('a', 'z')]);
        let key = ir.repeat(letters, 1, None);
        let key = ir.capture("key", key);
        let equals = ir.literal("=");
        let digit = ir.set(&[('0', '9')]);
        let value = ir.repeat(digit, 1, None);
        let value = ir.capture("value", value);
        ir.seq(&[key, equals, value])
    });
    let text = "a=1, bb=22!";
    assert_eq!(p.split(text).unwrap(), ["", ", ", "!"]);
    let template = [
        TemplatePart::Capture(vec!["value".into()]),
        TemplatePart::Literal("<-".into()),
        TemplatePart::Capture(vec!["key".into()]),
    ];
    assert_eq!(p.replace(text, &template).unwrap(), "1<-a, 22<-bb!");
    let unknown = [TemplatePart::Capture(vec!["nope".into()])];
    assert_eq!(
        p.replace(text, &unknown),
        Err(MatchError::UnknownCapture { part: 0 })
    );
    assert_eq!(p.ambiguity_analysis(), &AmbiguityAnalysis::Unambiguous);
    let found = p.find(text).unwrap().unwrap();
    assert_eq!(found.captures, [Some(0..1), Some(2..3)]);
    assert_eq!(p.capture_names(), [["key"], ["value"]]);
}

#[test]
fn an_absent_optional_capture_is_none_and_replaces_as_empty() {
    let p = build(Extent::Search, |ir| {
        let x = ir.literal("x");
        let c = ir.capture("x", x);
        let optional = ir.repeat(c, 0, Some(1));
        let y = ir.literal("y");
        ir.seq(&[optional, y])
    });
    assert_eq!(p.find("y").unwrap().unwrap().captures, [None]);
    let template = [TemplatePart::Capture(vec!["x".into()])];
    assert_eq!(p.replace("y-xy", &template).unwrap(), "-x");
}

#[test]
fn each_line_runs_each_line_separately() {
    let p = build(Extent::EachLine(LineFamily::Safex), |ir| {
        let any = ir.set(&[('\0', '\u{D7FF}'), ('\u{E000}', '\u{10FFFF}')]);
        ir.repeat(any, 0, None)
    });
    // Even "any character" cannot consume a break: each line is its own run.
    assert_eq!(spans(&p, "ab\r\nc\rd\n"), [(0, 2), (4, 5), (6, 7), (8, 8)]);
    assert_eq!(spans(&p, ""), [(0, 0)]);
    assert_eq!(p.split("ab\nc").unwrap(), ["", "\n", ""]);
}

#[test]
fn nothing_is_between_cr_and_lf() {
    for kind in [
        PositionKind::StartOfLine(LineFamily::Safex),
        PositionKind::EndOfLine(LineFamily::Safex),
    ] {
        let p = build(Extent::Search, |ir| ir.position(kind));
        assert!(
            !spans(&p, "a\r\nb").iter().any(|&(s, _)| s == 2),
            "{kind:?}"
        );
    }
}

#[test]
fn fixed_start_extents_refuse_iteration() {
    for extent in [Extent::WholeText, Extent::AtStart] {
        let p = build(extent, |ir| ir.literal("a"));
        assert!(p.allowed_operations().allows(Operation::Find));
        for (operation, result) in [
            (Operation::FindAll, p.find_all("a").map(|_| ())),
            (Operation::Split, p.split("a").map(|_| ())),
            (Operation::Replace, p.replace("a", &[]).map(|_| ())),
        ] {
            let error = result.unwrap_err();
            assert_eq!(error, MatchError::OperationNotAllowed { operation });
            assert!(error.to_string().starts_with("SFX-OP-001"));
        }
    }
}

#[test]
fn the_handle_reports_what_it_was_built_with() {
    let p = build(Extent::AtStart, |ir| ir.literal("a"));
    assert_eq!(p.extent(), Extent::AtStart);
    assert_eq!(p.limits(), Limits::default());
    assert_eq!(p.policies(), Default::default());
    assert_eq!(p.weighted_size(), 3);
}
