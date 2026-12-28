use super::*;
use crate::{compile, SourceLimits};

fn ranges(source: &str, rule: Rule) -> Vec<(u32, u32)> {
    let (atoms, _) = parse_rule(source, &Options::default(), rule).unwrap();
    let Atom::Set { ranges, .. } = atoms.into_iter().next().unwrap() else {
        panic!("set expected")
    };
    ranges
}
#[test]
fn owned_wrong_union_endpoints_and_singleton_emission_are_observable() {
    for (source, fault) in [
        ("['a'-'z']", Rule::WrongUnion),
        ("['a'-'z']", Rule::ExcludeHigh),
        ("['\r\r']", Rule::NormalizeCr),
    ] {
        assert_ne!(ranges(source, Rule::Sound), ranges(source, fault));
    }
}
#[test]
fn owned_stage_and_storage_failures_remain_typed_core_refusals() {
    for rule in [
        Rule::BadChild,
        Rule::BadRange,
        Rule::BadKind,
        Rule::RefuseStorage,
        Rule::RefuseRangeStorage,
    ] {
        let error = parse_rule("['a']", &Options::default(), rule)
            .err()
            .unwrap();
        assert_eq!(error.code, "SFX-POM-008");
        assert_eq!(error.category, Category::CoreRefusal);
    }
}
#[test]
fn independent_controls_detect_omitted_shared_limits_at_joins() {
    for (options, fault) in [
        (
            Options {
                max_class_items: 1,
                ..Options::default()
            },
            Rule::OmitItemBudget,
        ),
        (
            Options {
                max_class_ranges: 3,
                ..Options::default()
            },
            Rule::OmitRangeBudget,
        ),
        (
            Options {
                max_translation_work: 0,
                ..Options::default()
            },
            Rule::OmitWork,
        ),
    ] {
        assert!(parse_rule("['ac'] ['xz']", &options, Rule::Sound).is_err());
        assert!(parse_rule("['ac'] ['xz']", &options, fault).is_ok());
    }
}
#[test]
fn shared_work_exact_boundary_and_public_limit_ceilings_cannot_reset() {
    let options = Options::default();
    let (_, work) = parse("['a'-'z'] ['0'-'9']", &options).unwrap();
    let used = work.used;
    assert!(parse(
        "['a'-'z'] ['0'-'9']",
        &Options {
            max_translation_work: used,
            ..options
        }
    )
    .is_ok());
    assert!(parse(
        "['a'-'z'] ['0'-'9']",
        &Options {
            max_translation_work: used - 1,
            ..options
        }
    )
    .is_err());
    let mut work = Work {
        used: usize::MAX,
        bound: usize::MAX,
    };
    assert_eq!(work.charge(1, 0..0).unwrap_err().code, "SFX-POM-012");
}

/// A malformed owned provider tree must not become a second source parser.
/// Start with real shared-provider tokens/ranges, alter ONLY our local tree,
/// then exercise the typed consumer at that boundary. No provider is patched.
fn with_stage(source: &str, test: impl FnOnce(&mut Converter<'_>, GrammarASTNode)) {
    let options = Options::default();
    let snapshot = GrammarLexer::tokenize_source_with_ranges(
        source,
        &tokens::token_grammar(),
        LexicalLimits {
            max_source_bytes: 1024,
            max_pieces: 64,
            max_retained_bytes: 65536,
            max_work: 65536,
        },
    )
    .unwrap();
    let mut spans = vec![0..0; snapshot.tokens().len()];
    for piece in snapshot.pieces() {
        if let LexicalPieceKind::Token(i) | LexicalPieceKind::Eof(i) = piece.kind {
            spans[i] = piece.range.start.byte_offset..piece.range.end.byte_offset;
        }
    }
    let tokens = snapshot.into_tokens();
    let tree = GrammarParser::new(tokens.clone(), grammar::parser_grammar())
        .parse()
        .unwrap();
    let mut converter = Converter {
        source,
        tokens: &tokens,
        spans: &spans,
        at: 0,
        total: 0,
        items: 0,
        ranges: 0,
        options: &options,
        work: Work {
            used: 0,
            bound: 65536,
        },
        _rule: Rule::Sound,
    };
    test(&mut converter, tree);
}
fn inner(tree: &GrammarASTNode) -> GrammarASTNode {
    let ASTNodeOrToken::Node(atom) = &tree.children[0] else {
        panic!("atom expected")
    };
    let ASTNodeOrToken::Node(value) = &atom.children[0] else {
        panic!("value expected")
    };
    value.clone()
}
#[test]
fn malformed_owned_literal_stage_shapes_are_not_execution_certificates() {
    for fault in 0..4 {
        with_stage("'a'", |converter, tree| {
            let mut literal = inner(&tree);
            match fault {
                0 => literal.rule_name = "unoffered".to_owned(),
                1 => literal.children.clear(),
                2 => literal.children[0] = ASTNodeOrToken::Node(literal.clone()),
                3 => {
                    let ASTNodeOrToken::Token(t) = &mut literal.children[0] else {
                        panic!("token expected")
                    };
                    t.type_name = Some("OTHER".to_owned());
                }
                _ => unreachable!(),
            }
            assert_eq!(converter.literal(&literal).unwrap_err().code, "SFX-POM-008");
        });
    }
    with_stage("'a'", |converter, tree| {
        assert_eq!(
            converter
                .take(&ASTNodeOrToken::Node(tree), "RAW_TEXT")
                .unwrap_err()
                .code,
            "SFX-POM-008"
        )
    });
}
#[test]
fn malformed_owned_set_items_endpoints_and_delimiters_fail_closed() {
    for fault in 0..6 {
        with_stage("['a'-'z']", |converter, tree| {
            let mut set = inner(&tree);
            if fault == 0 {
                set.children.clear();
            } else if fault == 1 {
                set.children[1] = set.children[0].clone();
            } else {
                let ASTNodeOrToken::Node(item) = &mut set.children[1] else {
                    panic!("item expected")
                };
                match fault {
                    2 => item.rule_name = "unoffered".to_owned(),
                    3 => item.children.clear(),
                    4 => item.children[0] = item.children[1].clone(),
                    5 => item.children[2] = item.children[1].clone(),
                    _ => unreachable!(),
                }
            }
            assert_eq!(converter.set(&set).err().unwrap().code, "SFX-POM-008");
        });
    }
}

#[test]
fn cpu_parser_admission_limits_and_invalid_cooked_data_fail_before_lowering() {
    let default = Options::default();
    for (source, source_limits, code) in [
        (
            "'é'",
            SourceLimits {
                max_source_bytes: 2,
                ..default.source
            },
            "SFX-POM-001",
        ),
        (
            "['a']",
            SourceLimits {
                max_pieces: 1,
                ..default.source
            },
            "SFX-POM-002",
        ),
        (
            "['a']",
            SourceLimits {
                max_descriptor_bytes: 0,
                ..default.source
            },
            "SFX-POM-002",
        ),
        (
            "['a']",
            SourceLimits {
                max_coordinate_work: 0,
                ..default.source
            },
            "SFX-POM-002",
        ),
        (
            "['a']",
            SourceLimits {
                max_parser_depth: 0,
                ..default.source
            },
            "SFX-POM-007",
        ),
        (
            "['a']",
            SourceLimits {
                max_literal_bytes: 0,
                ..default.source
            },
            "SFX-POM-006",
        ),
        (r#"["\n"]"#, default.source, "SFX-POM-004"),
    ] {
        let error = compile(
            source,
            &Options {
                source: source_limits,
                ..default
            },
        )
        .unwrap_err();
        assert_eq!(error.code(), code, "{source:?}");
        assert!(
            source.is_char_boundary(error.span().start)
                && source.is_char_boundary(error.span().end)
        );
    }
}

#[test]
fn quoted_class_data_and_range_endpoint_constraints_are_checked_locally() {
    for source in [
        "['']",
        "['é']",
        "['a'-'a']",
        "['z'-'a']",
        "['aa'-'z']",
        "['a'-'zz']",
        "['a'-'é']",
    ] {
        let error = parse(source, &Options::default()).err().unwrap();
        assert_eq!(error.code, "SFX-POM-011", "{source:?}");
        assert_eq!(error.category, Category::UnsupportedSemantics);
    }
}
