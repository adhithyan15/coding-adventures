//! The expected class values and spans are authored independently of decoding.
use super::*;

#[test]
fn class_ast_keeps_source_order_endpoint_pairs_and_original_brackets() {
    assert_eq!(
        parse(" [cab] ", &SourceLimits::default()).unwrap().root,
        Expression {
            kind: ExpressionKind::AsciiClass(AsciiClass::List(vec![b'c', b'a', b'b'])),
            span: 1..6
        }
    );
    assert_eq!(
        parse("[A-z]", &SourceLimits::default()).unwrap().root,
        Expression {
            kind: ExpressionKind::AsciiClass(AsciiClass::Range {
                first: b'A',
                last: b'z'
            }),
            span: 0..5
        }
    );
    for byte in (0u8..=127).filter(|b| b.is_ascii_alphanumeric() || *b == b'_') {
        let source = format!("[{}]", char::from(byte));
        assert_eq!(
            parse(&source, &SourceLimits::default()).unwrap().root.kind,
            ExpressionKind::AsciiClass(AsciiClass::List(vec![byte]))
        );
    }
    assert_eq!(PROFILE, "rosie-v1.4.1-r0c-syntax");
}

#[test]
fn class_profile_refuses_unsupported_data_without_claiming_upstream_invalidity() {
    for source in [
        "[]",
        "[aa]",
        "[a-a]",
        "[z-a]",
        "[^a]",
        "[:digit:]",
        "[a-zA-Z]",
        "[a b]",
        r"[\a]",
        "[é]",
        "[🙂]",
        "[a\0]",
        "[!]",
    ] {
        let error = parse(source, &SourceLimits::default()).unwrap_err();
        assert_eq!(
            (error.code, error.category, error.phase),
            (
                "SFX-ROS-014",
                Category::UnsupportedProfile,
                Phase::Conversion
            ),
            "{source:?}"
        );
        assert_eq!(error.span, 0..source.len());
    }
    for source in [
        "[[a][b]]", "[a] [b]", "([a])", "{([a])}", "[a]/[b]", "[a]*", "[a", "[a\n]", "[a]x",
    ] {
        assert!(
            parse(source, &SourceLimits::default()).is_err(),
            "{source:?}"
        );
    }
}

#[test]
fn class_items_conversion_and_ast_limits_are_aggregate_and_exact() {
    let source = "{[ab] {[c-d]}}";
    let exact = SourceLimits {
        max_class_items: 4,
        max_ast_nodes: 4,
        max_conversion_work: 23,
        ..SourceLimits::default()
    };
    assert!(parse(source, &exact).is_ok());
    let low = SourceLimits {
        max_class_items: 3,
        ..exact
    };
    let error = parse(source, &low).unwrap_err();
    assert_eq!((error.code, error.span), ("SFX-ROS-015", 7..12));
    assert_eq!(
        parse(
            source,
            &SourceLimits {
                max_conversion_work: 22,
                ..exact
            }
        )
        .unwrap_err()
        .code,
        "SFX-ROS-009"
    );
    assert_eq!(
        parse(
            source,
            &SourceLimits {
                max_ast_nodes: 3,
                ..exact
            }
        )
        .unwrap_err()
        .code,
        "SFX-ROS-009"
    );
    assert_eq!(
        parse(
            "[a]",
            &SourceLimits {
                max_class_items: 0,
                ..SourceLimits::default()
            }
        )
        .unwrap_err()
        .code,
        "SFX-ROS-015"
    );
    // Admission still beats a forced reservation refusal; one group cannot
    // reset another group's aggregate bound.
    assert_eq!(
        parse_under(
            source,
            &SourceLimits {
                max_class_items: 1,
                ..exact
            },
            Rule::RefuseClassStorage
        )
        .unwrap_err()
        .code,
        "SFX-ROS-015"
    );
    assert!(parse_under(source, &low, Rule::OmitClassBudget).is_ok());
}

#[test]
fn owned_bad_class_decoding_and_reservation_choices_are_detectable() {
    let limits = SourceLimits::default();
    for source in ["[ac]", "[a-z]"] {
        let sound = parse(source, &limits).unwrap();
        let bad = parse_under(source, &limits, Rule::WrongClassData).unwrap();
        assert_ne!(sound, bad);
    }
    assert_eq!(
        parse_under("[ab]", &limits, Rule::RefuseClassStorage)
            .unwrap_err()
            .code,
        "SFX-ROS-010"
    );
}

#[test]
fn caller_class_allowance_cannot_raise_the_hard_aggregate_ceiling() {
    let alphabet = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdefghijklmnopqrstuvwxyz";
    assert_eq!(alphabet.len(), 63);
    let mut source = String::from("{");
    for _ in 0..MAX_CLASS_ITEMS / 63 {
        source.push('[');
        source.push_str(alphabet);
        source.push_str("] ");
    }
    source.push('[');
    source.push_str(&alphabet[..MAX_CLASS_ITEMS % 63]);
    source.push_str("]}");
    let limits = SourceLimits {
        max_source_bytes: MAX_SOURCE_BYTES,
        max_class_items: usize::MAX,
        ..SourceLimits::default()
    };
    assert!(parse(&source, &limits).is_ok());
    source.pop();
    source.push_str(" [a]}");
    assert_eq!(parse(&source, &limits).unwrap_err().code, "SFX-ROS-015");
}
