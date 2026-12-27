//! A mandatory text-start assertion must not turn a short miss into a scan.
use safex_vm::ir::{LineFamily, PositionKind};
use safex_vm::{CheckedPattern, Extent, Ir, Limits, NodeId, Operation};
fn build(f: impl FnOnce(&mut Ir) -> NodeId) -> CheckedPattern {
    let mut ir = Ir::new();
    let root = f(&mut ir);
    CheckedPattern::compile(&ir.finish(root, Extent::Search), Limits::default()).unwrap()
}
fn anchored(ir: &mut Ir, text: &str) -> NodeId {
    let start = ir.position(PositionKind::StartOfText);
    let text = ir.literal(text);
    ir.seq(&[start, text])
}
#[test]
fn anchored_misses_read_only_the_first_character_and_keep_search_operations() {
    for branches in [false, true] {
        let p = build(|ir| {
            let a = anchored(ir, "abc");
            if branches {
                let b = anchored(ir, "xyz");
                ir.choice(&[a, b])
            } else {
                a
            }
        });
        let (small, small_usage) = p.find_with_usage("q").unwrap();
        let text = "q".repeat(1024 * 1024);
        let (large, large_usage) = p.find_with_usage(&text).unwrap();
        assert!(small.is_none() && large.is_none());
        assert_eq!(small_usage.steps, large_usage.steps);
        assert_eq!(small_usage.decode_steps, large_usage.decode_steps);
        assert!(p.allowed_operations().allows(Operation::FindAll));
        assert!(p.find_all(&text).unwrap().is_empty());
        assert!(p.is_match("abc").unwrap());
        assert_eq!(p.find_all("abcabc").unwrap().len(), 1);
        assert_eq!(p.split("abcabc").unwrap(), vec!["", "abc"]);
        assert_eq!(
            p.replace("abcabc", &[safex_vm::TemplatePart::Literal("X".into())])
                .unwrap(),
            "Xabc"
        );
    }
}
#[test]
fn an_unanchored_branch_still_finds_later_matches() {
    let p = build(|ir| {
        let a = anchored(ir, "a");
        let b = ir.literal("b");
        ir.choice(&[a, b])
    });
    assert_eq!(p.find("xxb").unwrap().unwrap().span, 2..3);
    let p = build(|ir| {
        let start = ir.position(PositionKind::StartOfText);
        let b = ir.literal("b");
        ir.choice(&[start, b])
    });
    assert_eq!(
        p.find_all("xxb")
            .unwrap()
            .iter()
            .map(|m| m.span.clone())
            .collect::<Vec<_>>(),
        vec![0..0, 2..3]
    );
}
#[test]
fn line_starts_are_not_text_starts() {
    let p = build(|ir| {
        let start = ir.position(PositionKind::StartOfLine(LineFamily::Safex));
        let a = ir.literal("a");
        ir.seq(&[start, a])
    });
    assert_eq!(p.find("x\na").unwrap().unwrap().span, 2..3);
}
#[test]
fn an_optional_anchor_does_not_restrict_the_search() {
    let p = build(|ir| {
        let start = ir.position(PositionKind::StartOfText);
        let optional = ir.repeat(start, 0, Some(1));
        let b = ir.literal("b");
        ir.seq(&[optional, b])
    });
    assert_eq!(p.find("xxb").unwrap().unwrap().span, 2..3);
}
