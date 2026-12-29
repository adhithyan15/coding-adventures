//! Owned values distinguish syntax, profile admission and semantic eligibility.
use super::*;
use crate::{parse, ExpressionKind, SourceLimits};

#[test]
fn opt_in_choices_preserve_group_structure_ranges_and_legacy_refusals() {
    let source = " \t{ {\"a\" [bc]} / {[de] \"f\"} }\r\n";
    let syntax = parse_choices(source, &SourceLimits::default(), &ChoiceLimits::default()).unwrap();
    assert_eq!(syntax.profile, CHOICE_PROFILE);
    assert_eq!(syntax.root.span, 2..29);
    let ExpressionKind::Choice(arms) = syntax.root.kind else {
        panic!("choice")
    };
    assert_eq!(arms.len(), 2);
    assert_eq!(arms[0].span, 4..14);
    assert_eq!(arms[1].span, 17..27);
    assert!(matches!(arms[0].kind, ExpressionKind::RawGroup(_)));
    let old = parse(source, &SourceLimits::default()).unwrap_err();
    assert_eq!(old.code, "SFX-ROS-003");
    assert_eq!(old.profile, crate::PROFILE);
}

#[test]
fn grouped_raw_grammar_refuses_precedence_ambiguity_and_outside_profile_forms() {
    for source in [
        "\"a\" / \"b\"",
        "{\"a\" \"b\" / \"c\" \"d\"}",
        "{\"a\" /}",
        "{/ \"a\"}",
        "{\"a\" // \"b\"}",
        "(\"a\" / \"b\")",
        "{\"a\" / name}",
        "{\"a\" / \"\"}",
        "{\"a\" / [aa]}",
        "{\"a\" / \"é\"}",
        "{\"a\" / \"b\"} trailing",
    ] {
        assert!(
            parse_choices(source, &SourceLimits::default(), &ChoiceLimits::default()).is_err(),
            "{source}"
        );
    }
    for source in [
        "{\"/{}\" / \"abc\"}",
        "{\"a\" / [bc]}",
        "{\"a\" / {\"b\" / \"c\"}}",
    ] {
        parse_choices(source, &SourceLimits::default(), &ChoiceLimits::default()).unwrap();
    }
}

#[test]
fn aggregate_choice_admission_and_private_faults_are_observable() {
    let source = "{{\"a\" / \"b\"} {\"c\" / \"d\"}}";
    let source_limits = SourceLimits::default();
    let exact = ChoiceLimits {
        max_arms_per_choice: 2,
        max_total_arms: 4,
        max_choice_nodes: 2,
    };
    parse_choices(source, &source_limits, &exact).unwrap();
    for limits in [
        ChoiceLimits {
            max_arms_per_choice: 1,
            ..exact
        },
        ChoiceLimits {
            max_total_arms: 3,
            ..exact
        },
        ChoiceLimits {
            max_choice_nodes: 1,
            ..exact
        },
    ] {
        let error = parse_choices(source, &source_limits, &limits).unwrap_err();
        assert_eq!(error.code, "SFX-ROS-016");
        assert_eq!(error.phase, Phase::Admission);
    }
    let tight = ChoiceLimits {
        max_total_arms: 3,
        ..exact
    };
    assert!(parse_under(source, &source_limits, &tight, ChoiceRule::SkipGuard).is_err());
    assert!(parse_under(
        source,
        &source_limits,
        &tight,
        ChoiceRule::SkipConversionBudget
    )
    .is_err());
    assert!(parse_under(source, &source_limits, &tight, ChoiceRule::OmitBudgets).is_ok());
    let simple = "{\"a\" / \"b\"}";
    let sound = parse_choices(simple, &source_limits, &exact).unwrap();
    for fault in [ChoiceRule::ReverseArms, ChoiceRule::DropArm] {
        assert_ne!(
            sound,
            parse_under(simple, &source_limits, &exact, fault).unwrap()
        );
    }
    for fault in [ChoiceRule::RefuseArms, ChoiceRule::BadTail] {
        assert_eq!(
            parse_under(simple, &source_limits, &exact, fault)
                .unwrap_err()
                .category,
            Category::CoreRefusal
        );
    }
}

#[test]
fn source_stage_limits_and_exact_conversion_work_remain_independent() {
    let source = "{\"a\" / \"b\"}";
    let base = SourceLimits::default();
    let choices = ChoiceLimits::default();
    // source/item/group, opening token, tail, two child edges, two item/leaf/
    // token/decoded-byte paths, slash and close = 17 conversion work units.
    parse_choices(
        source,
        &SourceLimits {
            max_conversion_work: 17,
            max_ast_nodes: 3,
            max_literal_bytes: 2,
            ..base
        },
        &choices,
    )
    .unwrap();
    for (limits, code) in [
        (
            SourceLimits {
                max_conversion_work: 16,
                ..base
            },
            "SFX-ROS-009",
        ),
        (
            SourceLimits {
                max_ast_nodes: 2,
                ..base
            },
            "SFX-ROS-009",
        ),
        (
            SourceLimits {
                max_literal_bytes: 1,
                ..base
            },
            "SFX-ROS-006",
        ),
        (
            SourceLimits {
                max_source_bytes: 0,
                ..base
            },
            "SFX-ROS-001",
        ),
        (
            SourceLimits {
                max_pieces: 0,
                ..base
            },
            "SFX-ROS-002",
        ),
        (
            SourceLimits {
                max_descriptor_bytes: 0,
                ..base
            },
            "SFX-ROS-002",
        ),
        (
            SourceLimits {
                max_coordinate_work: 0,
                ..base
            },
            "SFX-ROS-002",
        ),
        (
            SourceLimits {
                max_parser_depth: 0,
                ..base
            },
            "SFX-ROS-008",
        ),
        (
            SourceLimits {
                max_nesting: 0,
                ..base
            },
            "SFX-ROS-007",
        ),
    ] {
        let error = parse_choices(source, &limits, &choices).unwrap_err();
        assert_eq!(error.code, code);
        assert_eq!(error.profile, CHOICE_PROFILE);
    }
    assert_eq!(
        parse_choices(
            "{[ab] / \"a\"}",
            &SourceLimits {
                max_class_items: 1,
                ..base
            },
            &choices
        )
        .unwrap_err()
        .code,
        "SFX-ROS-015"
    );
    assert!(parse_choices(
        source,
        &SourceLimits {
            max_nesting: 1,
            ..base
        },
        &choices
    )
    .is_ok());
    assert_eq!(
        parse_choices(
            "{{\"a\" / \"b\"}}",
            &SourceLimits {
                max_nesting: 1,
                ..base
            },
            &choices
        )
        .unwrap_err()
        .code,
        "SFX-ROS-007"
    );
}

#[test]
fn raised_choice_configuration_cannot_bypass_any_hard_ceiling() {
    let all = ChoiceLimits {
        max_arms_per_choice: usize::MAX,
        max_total_arms: usize::MAX,
        max_choice_nodes: usize::MAX,
    };
    let source = |arms: usize| format!("{{{}}}", vec!["\"a\""; arms].join(" / "));
    parse_choices(&source(16), &SourceLimits::default(), &all).unwrap();
    assert_eq!(
        parse_choices(&source(17), &SourceLimits::default(), &all)
            .unwrap_err()
            .code,
        "SFX-ROS-016"
    );
    let group = source(16);
    let total = format!("{{{}}}", vec![group; 17].join(" "));
    assert_eq!(
        parse_choices(&total, &SourceLimits::default(), &all)
            .unwrap_err()
            .code,
        "SFX-ROS-016"
    );
    let group = source(2);
    let exact = format!("{{{}}}", vec![group.clone(); 64].join(" "));
    parse_choices(&exact, &SourceLimits::default(), &all).unwrap();
    let over = format!("{{{exact} {group}}}");
    assert_eq!(
        parse_choices(&over, &SourceLimits::default(), &all)
            .unwrap_err()
            .code,
        "SFX-ROS-016"
    );
    let nested = format!("{}\"a\"{}", "{".repeat(33), "}".repeat(33));
    assert_eq!(
        parse_choices(
            &nested,
            &SourceLimits {
                max_nesting: usize::MAX,
                ..SourceLimits::default()
            },
            &all
        )
        .unwrap_err()
        .code,
        "SFX-ROS-007"
    );
}

#[test]
fn closed_choice_conversion_rejects_malformed_owned_cst_shapes() {
    let source = "{\"a\" / \"b\"}";
    let limits = SourceLimits::default();
    let choices = ChoiceLimits::default();
    let Recognized {
        tokens,
        spans,
        tree,
    } = recognize(
        source,
        &limits,
        Rule::Sound,
        SyntaxTables {
            tokens: crate::_choice_tokens::token_grammar,
            parser: crate::_choice_grammar::parser_grammar,
        },
        &|_, _| Ok(()),
    )
    .unwrap();
    let fresh = || ChoiceConverter {
        base: Converter {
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
        },
        choices,
        budget: BranchBudget::default(),
        _rule: ChoiceRule::Sound,
    };
    fn group(tree: &mut GrammarASTNode) -> &mut GrammarASTNode {
        if tree.rule_name == "raw_group" {
            return tree;
        }
        let ASTNodeOrToken::Node(child) = &mut tree.children[0] else {
            panic!("authored path")
        };
        group(child)
    }
    for fault in 0..9 {
        let mut bad = tree.clone();
        if fault == 0 {
            bad.rule_name = "unknown".into();
        } else if fault == 1 {
            bad.children[0] = ASTNodeOrToken::Token(tokens[0].clone());
        } else {
            let raw = group(&mut bad);
            if fault == 2 {
                raw.children.pop();
            } else if fault == 3 {
                raw.children[1] = ASTNodeOrToken::Token(tokens[0].clone());
            } else if fault == 4 {
                let ASTNodeOrToken::Node(first) = &mut raw.children[1] else {
                    panic!()
                };
                first.rule_name = "literal".into();
            } else {
                let ASTNodeOrToken::Node(tail) = &mut raw.children[2] else {
                    panic!()
                };
                match fault {
                    5 => {
                        tail.children.pop();
                    }
                    6 => {
                        tail.children[1] = ASTNodeOrToken::Token(tokens[0].clone());
                    }
                    7 => {
                        let ASTNodeOrToken::Node(child) = &mut tail.children[1] else {
                            panic!()
                        };
                        child.rule_name = "literal".into();
                    }
                    8 => {
                        tail.children[0] = ASTNodeOrToken::Token(tokens[1].clone());
                    }
                    _ => unreachable!(),
                }
            }
        }
        assert_eq!(
            fresh().convert(&bad).unwrap_err().code,
            "SFX-ROS-010",
            "fault {fault}"
        );
    }
}
