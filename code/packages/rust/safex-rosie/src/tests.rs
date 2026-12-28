//! Independent finite examples, precise boundary probes and owned bad choices.
//! No real allocator/provider is patched and no upstream executable is invoked.
use super::*;

fn literal(value: &str, span: Range<usize>) -> Expression {
    Expression {
        kind: ExpressionKind::Literal(value.into()),
        span,
    }
}
fn group(children: Vec<Expression>, span: Range<usize>) -> Expression {
    Expression {
        kind: ExpressionKind::RawGroup(children),
        span,
    }
}
fn ordinary(source: &str) -> Syntax {
    parse(source, &SourceLimits::default()).unwrap()
}

#[test]
fn printable_ascii_quotes_backslashes_and_raw_structure_are_exact() {
    for byte in b' '..=b'~' {
        let escaped = match byte {
            b'"' => "\\\"".into(),
            b'\\' => "\\\\".into(),
            other => char::from(other).to_string(),
        };
        let source = format!("\"{escaped}\"");
        assert_eq!(
            ordinary(&source).root,
            literal(&char::from(byte).to_string(), 0..source.len())
        );
    }
    assert_eq!(
        ordinary("{\"a\" {\"b\"}} ").root,
        group(
            vec![literal("a", 1..4), group(vec![literal("b", 6..9)], 5..10)],
            0..11
        )
    );
    // Braces and punctuation within quotes are data, not lexer state changes.
    assert_eq!(ordinary("\"{()}/#--}\"").root, literal("{()}/#--}", 0..11));
    assert_eq!(
        ordinary(" \t\r\n{ \"a b\"\t\"c\"\r\n} ").root,
        group(vec![literal("a b", 6..11), literal("c", 12..15)], 4..18)
    );
}

#[test]
fn cooked_ambient_sequences_and_every_unoffered_feature_are_refusals() {
    for source in [
        "\"a\" \"b\"",
        "(\"a\")",
        "{(\"a\")}",
        "\"a\"/\"b\"",
        "\"a\"*",
        "name",
        "import x",
        "--comment\n\"a\"",
        "#tag",
        "#\"a\"",
        "[ab]/[cd]",
        "!\"a\"",
        "'a'",
    ] {
        let error = parse(source, &SourceLimits::default()).unwrap_err();
        assert_eq!(error.code, "SFX-ROS-003", "{source:?}");
        assert_eq!(error.category, Category::UnsupportedProfile);
        assert!(!error.message.contains(source));
    }
    for source in ["", " \r\n", "{}", "{ }", "{\"a\"", "\"a", "{", "}", "\""] {
        assert_eq!(
            parse(source, &SourceLimits::default()).unwrap_err().code,
            "SFX-ROS-005",
            "{source:?}"
        );
    }
}

#[test]
fn data_outside_profile_is_not_claimed_invalid_upstream() {
    for c in [
        '\0', '\n', '\r', '\t', '\u{7f}', 'é', 'λ', '🙂', '\u{0085}', '\u{00a0}', '\u{2028}',
    ] {
        let source = format!("\"{c}\"");
        let e = parse(&source, &SourceLimits::default()).unwrap_err();
        assert_eq!(
            (e.code, e.category, e.span),
            ("SFX-ROS-004", Category::UnsupportedProfile, 0..source.len())
        );
    }
    for source in ["\"\"", r#""\n""#, r#""\x41""#, r#""\u0041""#, r#""\q""#] {
        assert_eq!(
            parse(source, &SourceLimits::default()).unwrap_err().code,
            "SFX-ROS-004"
        );
    }
    for c in [
        '\u{000b}', '\u{000c}', '\u{0085}', '\u{00a0}', '\u{2000}', '\u{2028}', '🙂',
    ] {
        let source = format!("{c}\"a\"");
        let error = parse(&source, &SourceLimits::default()).unwrap_err();
        assert_eq!(error.code, "SFX-ROS-003");
        assert!(
            source.is_char_boundary(error.span.start) && source.is_char_boundary(error.span.end)
        );
    }
}

#[test]
fn source_and_shared_lexical_limits_are_finite_and_independent() {
    let source = "\"ab\"";
    let mut limits = SourceLimits {
        max_source_bytes: source.len(),
        max_pieces: 2,
        max_literal_bytes: 2,
        ..SourceLimits::default()
    };
    assert!(parse(source, &limits).is_ok());
    limits.max_source_bytes -= 1;
    assert_eq!(parse(source, &limits).unwrap_err().code, "SFX-ROS-001");
    limits.max_source_bytes = usize::MAX;
    assert_eq!(
        parse(&"x".repeat(MAX_SOURCE_BYTES + 1), &limits)
            .unwrap_err()
            .code,
        "SFX-ROS-001"
    );
    let unicode = "é";
    limits.max_source_bytes = 1;
    assert_eq!(parse(unicode, &limits).unwrap_err().span, 0..0);
    for field in 0..3 {
        let mut limits = SourceLimits::default();
        match field {
            0 => limits.max_pieces = 1,
            1 => limits.max_descriptor_bytes = 0,
            _ => limits.max_coordinate_work = 0,
        }
        let error = parse(source, &limits).unwrap_err();
        assert_eq!(
            (error.code, error.category),
            ("SFX-ROS-002", Category::AnalysisLimit)
        );
    }
    // Trivia consumes pieces even though it does not become a parser token.
    limits = SourceLimits {
        max_pieces: 2,
        ..SourceLimits::default()
    };
    assert_eq!(parse(" \"ab\"", &limits).unwrap_err().code, "SFX-ROS-002");
}

#[test]
fn nesting_is_admitted_before_recursive_parsing_and_has_a_hard_ceiling() {
    let nested = |n: usize| format!("{}\"a\"{}", "{".repeat(n), "}".repeat(n));
    let tree = ordinary(&nested(MAX_NESTING));
    let mut cursor = &tree.root;
    for _ in 0..MAX_NESTING {
        let ExpressionKind::RawGroup(children) = &cursor.kind else {
            panic!("raw group lost")
        };
        assert_eq!(children.len(), 1);
        cursor = &children[0];
    }
    assert!(matches!(cursor.kind, ExpressionKind::Literal(_)));
    let limits = SourceLimits {
        max_nesting: usize::MAX,
        max_parser_depth: 0,
        ..SourceLimits::default()
    };
    assert_eq!(
        parse(&nested(MAX_NESTING + 1), &limits).unwrap_err().code,
        "SFX-ROS-007"
    );
    let limits = SourceLimits {
        max_nesting: 0,
        ..SourceLimits::default()
    };
    assert!(parse("\"{}\"", &limits).is_ok());
    assert_eq!(parse("{\"a\"}", &limits).unwrap_err().code, "SFX-ROS-007");
    let limits = SourceLimits {
        max_nesting: 1,
        ..SourceLimits::default()
    };
    assert!(parse("{\"a\"}{\"b\"}", &limits).is_err());
    assert!(parse("{\"a\"}", &limits).is_ok());
    assert_eq!(parse(&nested(2), &limits).unwrap_err().code, "SFX-ROS-007");
    let limits = SourceLimits {
        max_parser_depth: 0,
        ..SourceLimits::default()
    };
    assert_eq!(parse("\"a\"", &limits).unwrap_err().code, "SFX-ROS-008");
}

#[test]
fn decoded_nodes_and_conversion_work_use_exact_limits() {
    let mut limits = SourceLimits {
        max_ast_nodes: 1,
        max_conversion_work: 4,
        max_literal_bytes: 1,
        ..SourceLimits::default()
    };
    assert!(parse("\"a\"", &limits).is_ok());
    limits.max_conversion_work -= 1;
    assert_eq!(parse("\"a\"", &limits).unwrap_err().code, "SFX-ROS-009");
    limits.max_conversion_work = 100;
    limits.max_ast_nodes = 0;
    assert_eq!(parse("\"a\"", &limits).unwrap_err().code, "SFX-ROS-009");
    limits.max_ast_nodes = 2;
    assert!(parse("{\"a\"}", &limits).is_ok());
    limits.max_ast_nodes = 1;
    assert_eq!(parse("{\"a\"}", &limits).unwrap_err().code, "SFX-ROS-009");
    limits = SourceLimits {
        max_literal_bytes: 2,
        ..SourceLimits::default()
    };
    assert!(parse("{\"a\"\"b\"}", &limits).is_ok());
    limits.max_literal_bytes = 1;
    assert_eq!(
        parse("{\"a\"\"b\"}", &limits).unwrap_err().code,
        "SFX-ROS-006"
    );
}

#[test]
fn independent_observations_detect_owned_wrong_decoding_structure_spans_and_eof() {
    let limits = SourceLimits::default();
    let a = ordinary(r#""\"\\""#);
    assert_eq!(a.root, literal("\"\\", 0..6));
    assert_ne!(
        parse_under(r#""\"\\""#, &limits, Rule::WrongEscape).unwrap(),
        a
    );
    assert_ne!(
        parse_under("\"a\"", &limits, Rule::ShiftSpan).unwrap(),
        ordinary("\"a\"")
    );
    assert_ne!(
        parse_under("{\"a\"}", &limits, Rule::FlattenRaw).unwrap(),
        ordinary("{\"a\"}")
    );
    let trailing = "\"a\"x";
    assert!(parse(trailing, &limits).is_err());
    assert!(parse_under(trailing, &limits, Rule::DropTrailing).is_ok());
    let limits = SourceLimits {
        max_nesting: 0,
        ..limits
    };
    assert!(parse("{\"a\"}", &limits).is_err());
    assert!(parse_under("{\"a\"}", &limits, Rule::IgnoreNesting).is_ok());
}

#[test]
fn owned_provider_and_storage_failures_have_static_typed_diagnostics() {
    for fault in [
        Rule::BadOrdinal,
        Rule::BadRange,
        Rule::BadKind,
        Rule::RefuseStorage,
    ] {
        let error =
            parse_under("\"secret-free fixture\"", &SourceLimits::default(), fault).unwrap_err();
        assert_eq!(
            (error.code, error.category),
            ("SFX-ROS-010", Category::CoreRefusal)
        );
        assert!(error.span.end <= 21);
        assert!(!error.to_string().contains("fixture"));
        assert_eq!(error.profile, PROFILE);
    }
    let original = lexer::token::LexerError {
        message: "untrusted-provider-data".into(),
        line: 1,
        column: 1,
    };
    let error = lexical_diagnostic(LexicalError::Lex(original), 3);
    assert_eq!(error.code, "SFX-ROS-005");
    assert!(!error.to_string().contains("untrusted"));
    let error = lexical_diagnostic(LexicalError::Unsupported("untrusted-provider-data"), 3);
    assert_eq!(error.code, "SFX-ROS-010");
}

#[test]
fn typed_conversion_rejects_owned_malformed_stage_outputs() {
    // Obtain a real shared CST, then corrupt only our owned output copies.
    // This tests the consumer boundary; no provider state is changed.
    let limits = SourceLimits::default();
    let source = "\"a\"";
    let snapshot = GrammarLexer::tokenize_source_with_ranges(
        source,
        &_tokens::token_grammar(),
        LexicalLimits::default(),
    )
    .unwrap();
    let tokens = snapshot.into_tokens();
    let spans = vec![0..3, 3..3];
    let tree = GrammarParser::new(tokens.clone(), _grammar::parser_grammar())
        .with_max_depth(128)
        .parse()
        .unwrap();
    let fresh = || Converter {
        source,
        tokens: &tokens,
        spans: &spans,
        at: 0,
        total: 0,
        class_items: 0,
        nodes: 0,
        work: 0,
        limits: &limits,
        _rule: Rule::Sound,
    };
    let mut wrong_rule = tree.clone();
    wrong_rule.rule_name = "unexpected".into();
    assert_eq!(
        fresh().convert(&wrong_rule).unwrap_err().code,
        "SFX-ROS-010"
    );
    let mut wrong_child = tree.clone();
    wrong_child.children[0] = ASTNodeOrToken::Token(tokens[0].clone());
    assert_eq!(
        fresh().convert(&wrong_child).unwrap_err().code,
        "SFX-ROS-010"
    );
    assert_eq!(
        fresh()
            .take(&ASTNodeOrToken::Node(tree), "TEXT")
            .unwrap_err()
            .code,
        "SFX-ROS-010"
    );
    let mut missing_ordinal = fresh();
    missing_ordinal.at = 100;
    assert_eq!(
        missing_ordinal
            .take(&ASTNodeOrToken::Token(tokens[0].clone()), "TEXT")
            .unwrap_err()
            .code,
        "SFX-ROS-010"
    );
    assert_eq!(fresh().decode(&(99..100)).unwrap_err().code, "SFX-ROS-010");
    assert_eq!(fresh().decode(&(0..1)).unwrap_err().code, "SFX-ROS-010");

    let source = "{\"a\"}";
    let snapshot = GrammarLexer::tokenize_source_with_ranges(
        source,
        &_tokens::token_grammar(),
        LexicalLimits::default(),
    )
    .unwrap();
    let tokens = snapshot.into_tokens();
    let spans = vec![0..1, 1..4, 4..5, 5..5];
    let tree = GrammarParser::new(tokens.clone(), _grammar::parser_grammar())
        .with_max_depth(128)
        .parse()
        .unwrap();
    let fresh = || Converter {
        source,
        tokens: &tokens,
        spans: &spans,
        at: 0,
        total: 0,
        class_items: 0,
        nodes: 0,
        work: 0,
        limits: &limits,
        _rule: Rule::Sound,
    };
    let mut token_instead_of_item = tree.clone();
    let ASTNodeOrToken::Node(raw) = &mut token_instead_of_item.children[0] else {
        panic!("expected raw CST")
    };
    raw.children[1] = ASTNodeOrToken::Token(tokens[1].clone());
    assert_eq!(
        fresh().convert(&token_instead_of_item).unwrap_err().code,
        "SFX-ROS-010"
    );
    let mut wrong_item_rule = tree;
    let ASTNodeOrToken::Node(raw) = &mut wrong_item_rule.children[0] else {
        panic!("expected raw CST")
    };
    let ASTNodeOrToken::Node(item) = &mut raw.children[1] else {
        panic!("expected item CST")
    };
    item.rule_name = "unexpected".into();
    assert_eq!(
        fresh().convert(&wrong_item_rule).unwrap_err().code,
        "SFX-ROS-010"
    );
}
