//! Owned bad choices falsify scope, structure, budgets and checked construction.
use super::*;

#[test]
fn defaults_and_raw_node_spans_are_explicit() {
    assert_eq!(Options::default().scope, Scope::AtStart);
    let source = " \t{\"a\" {\"b\"}} ";
    let value = translate(source, &Options::default()).unwrap();
    assert_eq!(value.profile, MATCH_PROFILE);
    assert_eq!(value.scope, Scope::AtStart);
    assert_eq!(value.pattern.extent, Extent::AtStart);
    assert_eq!(value.pattern.root, NodeId(3));
    assert_eq!(
        value
            .pattern
            .nodes
            .iter()
            .map(|n| n.span.start..n.span.end)
            .collect::<Vec<_>>(),
        [3..6, 8..11, 7..12, 2..13]
    );
    assert!(matches!(&value.pattern.nodes[2].kind, NodeKind::Seq(ids) if ids == &[NodeId(1)]));
    assert!(
        matches!(&value.pattern.nodes[3].kind, NodeKind::Seq(ids) if ids == &[NodeId(0), NodeId(2)])
    );
    assert_eq!(
        value.pattern.policies.match_policy,
        MatchPolicy::LeftmostFirst
    );
    let compiled = compile(source, &Options::default()).unwrap();
    assert_eq!(compiled.find("ab!"), Ok(Some(0..2)));
    assert_eq!(compiled.find("xab"), Ok(None));
    assert_eq!(compiled.find("a b"), Ok(None));
    assert_eq!(
        compile("\"a\"", &Options::default()).unwrap().is_match("A"),
        Ok(false)
    );
    assert_eq!(compiled.translation().profile, MATCH_PROFILE);
    assert_eq!(compiled.checked().capture_names().len(), 0);
}

#[test]
fn classes_lower_to_canonical_set_ir_with_bounded_work_and_owned_faults() {
    let source = "{[ab] {[c-d]}}";
    let exact = Options {
        max_ir_nodes: 4,
        max_lowering_work: 22,
        ..Options::default()
    };
    let value = translate(source, &exact).unwrap();
    assert_eq!(value.profile, "rosie-v1.4.1-r0c-ascii-class-cpu");
    assert_eq!(
        value
            .pattern
            .nodes
            .iter()
            .map(|n| n.span.start..n.span.end)
            .collect::<Vec<_>>(),
        [1..5, 7..12, 6..13, 0..14]
    );
    assert!(matches!(&value.pattern.nodes[0].kind,NodeKind::Set { ranges } if ranges==&[(97,98)]));
    assert!(matches!(&value.pattern.nodes[1].kind,NodeKind::Set { ranges } if ranges==&[(99,100)]));
    let ordered = translate("[zca_Ab]", &Options::default()).unwrap();
    assert!(
        matches!(&ordered.pattern.nodes[0].kind,NodeKind::Set { ranges } if ranges==&[(65,65),(95,95),(97,99),(122,122)])
    );
    let low = Options {
        max_lowering_work: 21,
        ..exact
    };
    assert_eq!(translate(source, &low).unwrap_err().code(), "SFX-ROS-012");
    assert_eq!(
        translate_under(source, &low, Rule::RefuseClassStorage)
            .unwrap_err()
            .code(),
        "SFX-ROS-012"
    );
    assert!(translate_under(source, &low, Rule::OmitWorkBudget).is_ok());
    assert_eq!(
        translate(
            "[a]",
            &Options {
                max_lowering_work: 3,
                ..Options::default()
            }
        )
        .unwrap_err()
        .code(),
        "SFX-ROS-012"
    );
    assert!(translate(
        "[a]",
        &Options {
            max_lowering_work: 4,
            ..Options::default()
        }
    )
    .is_ok());
    let sound = compile("[a-z]", &Options::default()).unwrap();
    let bad = compile_under("[a-z]", &Options::default(), Rule::WrongClass).unwrap();
    assert_eq!(sound.find("a"), Ok(Some(0..1)));
    assert_eq!(bad.find("a"), Ok(None));
    assert!(matches!(
        compile_under("[az]", &Options::default(), Rule::NoncanonicalClass),
        Err(CompileError::Core(_))
    ));
    assert_eq!(
        translate_under("[ab]", &Options::default(), Rule::RefuseClassStorage)
            .unwrap_err()
            .code(),
        "SFX-ROS-013"
    );
    assert!(matches!(
        compile(
            "[az]",
            &Options {
                vm: Limits {
                    max_class_ranges: 1,
                    ..Limits::default()
                },
                ..Options::default()
            }
        ),
        Err(CompileError::Core(_))
    ));
}

#[test]
fn node_and_two_walk_work_limits_admit_before_ir_reservation() {
    // Raw group + two literals = three nodes and two edges, visited twice.
    let source = "{\"a\" \"b\"}";
    let exact = Options {
        max_ir_nodes: 3,
        max_lowering_work: 10,
        ..Options::default()
    };
    assert!(translate(source, &exact).is_ok());
    let low_nodes = Options {
        max_ir_nodes: 2,
        ..exact
    };
    assert_eq!(
        translate(source, &low_nodes).unwrap_err().code(),
        "SFX-ROS-011"
    );
    let low_work = Options {
        max_lowering_work: 9,
        ..exact
    };
    assert_eq!(
        translate(source, &low_work).unwrap_err().code(),
        "SFX-ROS-012"
    );
    // Even a forced allocation refusal cannot run before the emission budget.
    assert_eq!(
        translate_under(source, &low_work, Rule::RefuseNodes)
            .unwrap_err()
            .code(),
        "SFX-ROS-012"
    );
    let zero_work = Options {
        max_lowering_work: 0,
        ..exact
    };
    assert_eq!(
        translate(source, &zero_work).unwrap_err().code(),
        "SFX-ROS-012"
    );
    assert!(translate_under(source, &low_nodes, Rule::OmitNodeBudget).is_ok());
    assert!(translate_under(source, &zero_work, Rule::OmitWorkBudget).is_ok());
    let literal = Options {
        max_ir_nodes: 1,
        max_lowering_work: 2,
        ..Options::default()
    };
    assert!(translate("\"a\"", &literal).is_ok());
    assert_eq!(
        translate(
            "\"a\"",
            &Options {
                max_lowering_work: 1,
                ..literal
            }
        )
        .unwrap_err()
        .code(),
        "SFX-ROS-012"
    );
    assert_eq!(
        translate(
            "\"a\"",
            &Options {
                max_ir_nodes: 0,
                ..literal
            }
        )
        .unwrap_err()
        .code(),
        "SFX-ROS-011"
    );
}

#[test]
fn core_compilation_and_query_errors_are_not_negative_matches() {
    let options = Options {
        vm: Limits {
            max_ast_nodes: 0,
            ..Limits::default()
        },
        ..Options::default()
    };
    let error = compile("\"a\"", &options).unwrap_err();
    assert!(matches!(error, CompileError::Core(_)));
    assert!(!error.code().is_empty());
    assert_eq!(error.profile(), MATCH_PROFILE);
    assert!(error.span().end <= 3);
    assert!(!error.to_string().is_empty());
    assert!(matches!(
        compile_under("{\"a\"}", &Options::default(), Rule::BadChild),
        Err(CompileError::Core(_))
    ));
    for limits in [
        Limits {
            max_input_bytes: 0,
            ..Limits::default()
        },
        Limits {
            max_match_steps: 0,
            ..Limits::default()
        },
        Limits {
            max_decode_steps: 0,
            ..Limits::default()
        },
    ] {
        let compiled = compile(
            "\"a\"",
            &Options {
                vm: limits,
                ..Options::default()
            },
        )
        .unwrap();
        assert!(compiled.is_match("a").is_err());
        assert!(compiled.find("a").is_err());
    }
}

#[test]
fn all_source_refusals_still_pass_through_shared_r0a_syntax() {
    for source in [
        "\"a\" \"b\"",
        "(\"a\")",
        "{(\"a\")}",
        "\"\"",
        "\"é\"",
        "name",
        "--comment\n\"a\"",
        "#tag",
        "\"a\"/\"b\"",
        "\"a\"*",
        "'pomsky'",
    ] {
        let error = compile(source, &Options::default()).unwrap_err();
        assert!(matches!(error, CompileError::Frontend(_)));
        assert_eq!(error.profile(), MATCH_PROFILE);
        assert!(source.is_char_boundary(error.span().start));
        assert!(source.is_char_boundary(error.span().end));
    }
    let options = Options {
        source: SourceLimits {
            max_source_bytes: 2,
            ..SourceLimits::default()
        },
        ..Options::default()
    };
    assert_eq!(
        compile("\"a\"", &options).unwrap_err().code(),
        "SFX-ROS-001"
    );
    let options = Options {
        source: SourceLimits {
            max_literal_bytes: 0,
            ..SourceLimits::default()
        },
        ..Options::default()
    };
    assert_eq!(
        compile("\"a\"", &options).unwrap_err().code(),
        "SFX-ROS-006"
    );
}

#[test]
fn independent_controls_detect_wrong_scope_order_spans_and_owned_refusals() {
    let options = Options::default();
    assert_eq!(compile("\"a\"", &options).unwrap().find("xa"), Ok(None));
    assert_eq!(
        compile_under("\"a\"", &options, Rule::WrongScope)
            .unwrap()
            .find("xa"),
        Ok(Some(1..2))
    );
    assert_eq!(
        compile("{\"a\" \"b\"}", &options).unwrap().find("ab"),
        Ok(Some(0..2))
    );
    assert_eq!(
        compile_under("{\"a\" \"b\"}", &options, Rule::ReverseChildren)
            .unwrap()
            .find("ab"),
        Ok(None)
    );
    let shifted = translate_under("\"a\"", &options, Rule::ShiftSpan).unwrap();
    assert_ne!(shifted.pattern.nodes[0].span, Span { start: 0, end: 3 });
    for (source, rule) in [("\"a\"", Rule::RefuseNodes), ("{\"a\"}", Rule::RefuseLinks)] {
        let error = translate_under(source, &options, rule).unwrap_err();
        assert_eq!(error.code(), "SFX-ROS-013");
        assert!(matches!(
            error,
            CompileError::Frontend(Diagnostic {
                category: Category::CoreRefusal,
                phase: Phase::Lowering,
                ..
            })
        ));
        assert!(!error.to_string().contains(source));
    }
}
