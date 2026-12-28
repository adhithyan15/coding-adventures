//! Independent examples price the complete expression, including joins. These
//! tests precede the new API; no old profile gains choice syntax accidentally.
use safex_pomsky::{
    compile, compile_choices, parse, parse_choices, translate_choices, Category,
    ChoiceExpressionKind as Kind, ChoiceLimits, ChoiceOptions, Options, Scope, SourceLimits,
    CHOICE_MATCH_PROFILE,
};

#[test]
fn choices_are_explicit_and_group_ranges_are_original_utf8_bytes() {
    let source = "# prefix\n('é' | 'ab')";
    assert!(parse(source, &SourceLimits::default()).is_err());
    assert!(compile(source, &Options::default()).is_err());
    let syntax = parse_choices(source, &ChoiceOptions::default()).unwrap();
    assert_eq!(syntax.profile, CHOICE_MATCH_PROFILE);
    assert_eq!(syntax.byte_width, 2);
    assert_eq!(syntax.root.span, 0..source.len());
    let Kind::Sequence(terms) = &syntax.root.kind else {
        panic!("root sequence")
    };
    let Kind::Group(inner) = &terms[0].kind else {
        panic!("explicit group")
    };
    assert_eq!(terms[0].span, 9..22);
    let Kind::Choice(arms) = &inner.kind else {
        panic!("explicit alternatives")
    };
    assert_eq!(arms.len(), 2);
    assert_eq!(arms[0].span, 10..14);
    assert_eq!(arms[1].span, 17..21);
    let translation = translate_choices(source, &ChoiceOptions::default()).unwrap();
    assert_eq!(translation.profile, CHOICE_MATCH_PROFILE);
    assert!(translation
        .pattern
        .nodes
        .iter()
        .any(|n| n.span.start == 9 && n.span.end == 22));
}

#[test]
fn recursive_grouping_and_equal_byte_width_differ_from_scalar_width() {
    for source in [
        "('é' | 'ab')",
        "(('é') | ('a' 'b'))",
        "'x' ('é' | 'ab') '!'",
        "('🙂' | 'éλ')",
    ] {
        let mut options = ChoiceOptions::default();
        options.cpu.scope = Scope::Search;
        let compiled = compile_choices(source, &options).unwrap();
        assert_eq!(compiled.translation().profile, CHOICE_MATCH_PROFILE);
        for text in ["", "é", "ab", "🙂", "éλ", "xé!", "xab!", "λxab!🙂"] {
            let found = compiled.find(text).unwrap();
            assert_eq!(compiled.is_match(text), Ok(found.is_some()));
        }
    }
    assert!(compile_choices("('é' | 'a')", &ChoiceOptions::default()).is_err());
    assert!(compile_choices("('é' | ('a' | 'b'))", &ChoiceOptions::default()).is_err());
    assert!(compile_choices("('a' | 'ab') 'c'", &ChoiceOptions::default()).is_err());
}

#[test]
fn malformed_unsupported_and_cr_data_are_refusals_never_negative_matches() {
    for source in [
        "",
        "()",
        "('a' |)",
        "(| 'a')",
        "('a' || 'b')",
        "'a' | 'b'",
        "('' | 'a')",
        "('a' | [''])",
        "('a' | ['z'-'a'])",
        "('a' | ['a'-'a'])",
        "('a' | [^'b'])",
        "('a' | 'b')+",
        "('a' | :('b'))",
        "('a' | 'b') trailing",
    ] {
        assert!(
            compile_choices(source, &ChoiceOptions::default()).is_err(),
            "{source:?}"
        );
    }
    for source in [
        "('a' | '\r')",
        "('a' | ['\r'])",
        "('a' | ['\n'-'\u{e}'])",
        "'\r' ('a' | 'b')",
    ] {
        let error = compile_choices(source, &ChoiceOptions::default()).unwrap_err();
        assert_eq!(error.profile(), CHOICE_MATCH_PROFILE);
        let safex_pomsky::ChoiceCompileError::Frontend(d) = error else {
            panic!("data refusal")
        };
        assert_eq!(d.category, Category::UnsupportedSemantics);
    }
    // The source-level CR is comment data, not quoted matching data.
    compile_choices(
        "# comment\r still comment\n('a' | 'b')",
        &ChoiceOptions::default(),
    )
    .unwrap();
    assert_eq!(
        compile("['\r']", &Options::default()).unwrap().find("\r"),
        Ok(Some(0..1))
    );
    assert_eq!(
        compile("'\r'", &Options::default()).unwrap().find("\n"),
        Ok(Some(0..1))
    );
}

#[test]
fn separately_admitted_choices_cannot_reset_aggregate_join_budgets() {
    let mut options = ChoiceOptions::default();
    options.limits.max_branch_arms = 2;
    for source in ["('a' | 'b')", "('c' | 'd')"] {
        compile_choices(source, &options).unwrap();
    }
    assert!(compile_choices("('a' | 'b') ('c' | 'd')", &options).is_err());
    let mut options = ChoiceOptions::default();
    options.cpu.max_class_items = 1;
    for source in ["(['a'] | 'b')", "(['c'] | 'd')"] {
        compile_choices(source, &options).unwrap();
    }
    assert!(compile_choices("(['a'] | 'b') (['c'] | 'd')", &options).is_err());
    let mut options = ChoiceOptions::default();
    options.cpu.source.max_literal_bytes = 2;
    compile_choices("('a' | 'b')", &options).unwrap();
    assert!(compile_choices("('a' | 'b') ('c' | 'd')", &options).is_err());
}

#[test]
fn node_storage_work_depth_and_core_limits_refuse_at_their_own_boundaries() {
    let source = "(('a' | ['bc']) 'x')";
    let defaults = ChoiceOptions::default();
    let count = translate_choices(source, &defaults)
        .unwrap()
        .pattern
        .nodes
        .len();
    let mut options = defaults;
    options.cpu.max_ir_nodes = count;
    compile_choices(source, &options).unwrap();
    options.cpu.max_ir_nodes = count - 1;
    assert!(compile_choices(source, &options).is_err());
    for limits in [
        ChoiceLimits {
            max_group_depth: 1,
            ..ChoiceLimits::default()
        },
        ChoiceLimits {
            max_arms_per_choice: 1,
            ..ChoiceLimits::default()
        },
        ChoiceLimits {
            max_branch_arms: 1,
            ..ChoiceLimits::default()
        },
        ChoiceLimits {
            max_semantic_nodes: 1,
            ..ChoiceLimits::default()
        },
        ChoiceLimits {
            max_semantic_storage_bytes: 0,
            ..ChoiceLimits::default()
        },
        ChoiceLimits {
            max_ir_storage_bytes: 0,
            ..ChoiceLimits::default()
        },
    ] {
        assert!(compile_choices(source, &ChoiceOptions { limits, ..defaults }).is_err());
    }
    let mut options = defaults;
    options.cpu.max_translation_work = 0;
    assert!(compile_choices(source, &options).is_err());
    let mut options = defaults;
    options.cpu.source.max_parser_depth = 1;
    assert!(compile_choices(source, &options).is_err());
    let mut options = defaults;
    options.cpu.vm.max_ast_nodes = 0;
    assert!(matches!(
        compile_choices(source, &options),
        Err(safex_pomsky::ChoiceCompileError::Core(_))
    ));
    let deep = format!("{}'a'{}", "(".repeat(17), ")".repeat(17));
    assert!(compile_choices(&deep, &defaults).is_err());
    let many = format!("({})", vec!["'a'"; 17].join(" | "));
    assert!(compile_choices(&many, &defaults).is_err());
    let mut options = defaults;
    options.cpu.source.max_pieces = 3;
    assert!(compile_choices("(((((((", &options).is_err());
}

#[test]
fn ascii_class_membership_and_quoted_punctuation_remain_data_in_choices() {
    fn quoted(c: char) -> String {
        format!(
            "\"{}\"",
            c.to_string().replace('\\', "\\\\").replace('"', "\\\"")
        )
    }
    let mut cases = 0;
    for byte in 0_u8..=127 {
        if byte == 13 {
            continue;
        }
        let source = format!("([{}] | '~')", quoted(char::from(byte)));
        let compiled = compile_choices(&source, &ChoiceOptions::default()).unwrap();
        for input in 0_u8..=127 {
            let text = char::from(input).to_string();
            assert_eq!(
                compiled.is_match(&text),
                Ok(input == byte || input == b'~'),
                "{byte}/{input}"
            );
            cases += 1;
        }
    }
    assert_eq!(cases, 16256);
    for source in [
        "(['a'-'f' 'd'-'z' 'a' '_'] | '!')",
        r#"("\"" | "\\")"#,
        "('(' | '|')",
        "('#' | '[')",
    ] {
        compile_choices(source, &ChoiceOptions::default()).unwrap();
    }
    assert!(compile_choices(r#"("\"" | '\\')"#, &ChoiceOptions::default()).is_err());
}
