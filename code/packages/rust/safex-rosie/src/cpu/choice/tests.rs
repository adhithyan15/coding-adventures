use super::*;
use safex_vm::{CompileError as CoreError, DiagnosticId, NodeKind};

#[test]
fn source_order_spans_fixed_width_and_requested_profile_survive_lowering() {
    let source = "{\"ab\" / {\"a\" [bc]}}";
    let value = translate_choices(source, &ChoiceOptions::default()).unwrap();
    assert_eq!(value.profile, CHOICE_MATCH_PROFILE);
    assert_eq!(value.scope, Scope::AtStart);
    let root = &value.pattern.nodes[value.pattern.root.0];
    assert_eq!((root.span.start, root.span.end), (0, source.len()));
    let NodeKind::Choice(arms) = &root.kind else {
        panic!("choice")
    };
    assert_eq!(arms.len(), 2);
    assert!(
        matches!(&value.pattern.nodes[arms[0].0].kind, NodeKind::Literal{text,..} if text=="ab")
    );
    assert!(
        matches!(&value.pattern.nodes[arms[1].0].kind, NodeKind::Seq(children) if children.len()==2)
    );
    let p = compile_choices(source, &ChoiceOptions::default()).unwrap();
    assert_eq!(p.find("ac!"), Ok(Some(0..2)));
    assert_eq!(p.find("xab"), Ok(None));
    assert!(crate::compile(source, &Options::default()).is_err());
    for source in [
        "{\"a\" / [ab]}",
        "{\"a\" / \"a\"}",
        "{\"x\" {\"a\" / [bc]} \"y\"}",
        "{\"a\" / {\"b\" / \"c\"}}",
    ] {
        compile_choices(source, &ChoiceOptions::default()).unwrap();
    }
}

#[test]
fn unequal_width_commitment_is_a_refusal_and_the_owned_fault_has_a_witness() {
    let source = "{{\"a\" / \"ab\"} \"c\"}";
    let error = compile_choices(source, &ChoiceOptions::default()).unwrap_err();
    assert_eq!(error.code(), "SFX-ROS-017");
    assert_eq!(error.profile(), CHOICE_MATCH_PROFILE);
    assert_eq!(error.span(), 1..13);
    let bad = translate_under(source, &ChoiceOptions::default(), Rule::SkipWidthCheck).unwrap();
    let checked = checked_translation(source, &Options::default(), bad).unwrap();
    assert_eq!(
        checked.find("abc"),
        Ok(Some(0..3)),
        "ordinary retry differs from PEG committing to a then failing at c"
    );
}

#[test]
fn exact_lowering_node_work_and_core_limits_keep_distinct_typed_causes() {
    let source = "{\"a\" / \"b\"}";
    let exact = ChoiceOptions {
        base: Options {
            max_ir_nodes: 3,
            max_lowering_work: 17,
            ..Options::default()
        },
        ..ChoiceOptions::default()
    };
    compile_choices(source, &exact).unwrap();
    let work = ChoiceOptions {
        base: Options {
            max_lowering_work: 16,
            ..exact.base
        },
        ..exact
    };
    assert_eq!(
        compile_choices(source, &work).unwrap_err().code(),
        "SFX-ROS-012"
    );
    assert!(translate_under(source, &work, Rule::OmitWidthWork).is_ok());
    let nodes = ChoiceOptions {
        base: Options {
            max_ir_nodes: 2,
            ..exact.base
        },
        ..exact
    };
    assert_eq!(
        compile_choices(source, &nodes).unwrap_err().code(),
        "SFX-ROS-011"
    );
    let core = ChoiceOptions {
        base: Options {
            vm: Limits {
                max_instructions: 0,
                ..Limits::default()
            },
            ..exact.base
        },
        ..exact
    };
    let error = compile_choices(source, &core).unwrap_err();
    assert!(matches!(
        error.cause(),
        CompileError::Core(CoreError { .. })
    ));
    assert_eq!(error.profile(), CHOICE_MATCH_PROFILE);
    assert!(!error.code().is_empty());
    for fault in [Rule::RefuseNodes, Rule::RefuseLinks] {
        let error = translate_under(source, &ChoiceOptions::default(), fault).unwrap_err();
        assert_eq!(error.code(), "SFX-ROS-013");
    }
}

#[test]
fn independent_lowering_branch_admission_and_order_controls_are_observable() {
    let source = "{\"a\" / \"b\"}";
    let ast = parse_choices(
        source,
        &crate::SourceLimits::default(),
        &ChoiceLimits::default(),
    )
    .unwrap();
    let limits = ChoiceLimits {
        max_total_arms: 1,
        ..ChoiceLimits::default()
    };
    let make_work = || Work {
        spent: 0,
        bound: 1000,
        _rule: Rule::Sound,
    };
    assert_eq!(
        width(
            &ast.root,
            &mut make_work(),
            &mut BranchBudget::default(),
            limits,
            Rule::Sound
        )
        .unwrap_err()
        .code(),
        "SFX-ROS-016"
    );
    assert_eq!(
        width(
            &ast.root,
            &mut make_work(),
            &mut BranchBudget::default(),
            limits,
            Rule::OmitChoiceBudget
        ),
        Ok(1)
    );
    let normal = translate_under(source, &ChoiceOptions::default(), Rule::Sound).unwrap();
    let changed =
        translate_under(source, &ChoiceOptions::default(), Rule::ReverseChildren).unwrap();
    assert_ne!(
        normal.pattern, changed.pattern,
        "equal-width match spans cannot reveal branch reordering; inspect inert IR"
    );
    let bad = translate_under(source, &ChoiceOptions::default(), Rule::BadChild).unwrap();
    assert_eq!(
        CheckedPattern::compile(&bad.pattern, Limits::default())
            .unwrap_err()
            .id,
        DiagnosticId::MalformedIr
    );
}

#[test]
fn eligibility_independently_refuses_corrupt_empty_or_nonascii_data_and_overflow() {
    for kind in [
        ExpressionKind::Literal(String::new()),
        ExpressionKind::Literal("é".into()),
        ExpressionKind::AsciiClass(crate::AsciiClass::List(vec![200])),
        ExpressionKind::AsciiClass(crate::AsciiClass::List(vec![])),
        ExpressionKind::AsciiClass(crate::AsciiClass::Range {
            first: 97,
            last: 200,
        }),
    ] {
        let expression = Expression { kind, span: 2..5 };
        let mut work = Work {
            spent: 0,
            bound: 1000,
            _rule: Rule::Sound,
        };
        assert_eq!(
            width(
                &expression,
                &mut work,
                &mut BranchBudget::default(),
                ChoiceLimits::default(),
                Rule::Sound
            )
            .unwrap_err()
            .code(),
            "SFX-ROS-017"
        );
    }
    assert_eq!(
        add_width(usize::MAX, 1, 4..8).unwrap_err().code(),
        "SFX-ROS-018"
    );
    assert_eq!(add_width(usize::MAX - 1, 1, 4..8), Ok(usize::MAX));
    assert_eq!(
        usize::MAX.wrapping_add(1),
        0,
        "owned wrapping substitute violates the positive-width invariant"
    );
    let expression = Expression {
        kind: ExpressionKind::RawGroup(vec![]),
        span: 0..2,
    };
    let mut work = Work {
        spent: 0,
        bound: 1000,
        _rule: Rule::Sound,
    };
    assert_eq!(
        width(
            &expression,
            &mut work,
            &mut BranchBudget::default(),
            ChoiceLimits::default(),
            Rule::Sound
        )
        .unwrap_err()
        .code(),
        "SFX-ROS-013"
    );
}

#[test]
fn public_choice_error_chains_keep_typed_causes_codes_and_requested_profiles() {
    // Users may log a readable diagnostic while inspecting its underlying
    // frontend/core type. Neither path may turn a refusal into no-match or
    // identify the newly requested profile as the legacy matching profile.
    for (source, options, core) in [
        ("{\"a\" / \"ab\"}", ChoiceOptions::default(), false),
        (
            "{\"a\" / \"b\"}",
            ChoiceOptions {
                base: Options {
                    vm: Limits {
                        max_instructions: 0,
                        ..Limits::default()
                    },
                    ..Options::default()
                },
                ..ChoiceOptions::default()
            },
            true,
        ),
    ] {
        let error = compile_choices(source, &options).unwrap_err();
        assert_eq!(error.profile(), CHOICE_MATCH_PROFILE);
        assert!(error.to_string().contains(error.code()));
        let cause = std::error::Error::source(&error)
            .unwrap()
            .downcast_ref::<CompileError>()
            .unwrap();
        assert_eq!(matches!(cause, CompileError::Core(_)), core);
        if let CompileError::Frontend(diagnostic) = cause {
            assert_eq!(diagnostic.profile, CHOICE_MATCH_PROFILE);
            assert!(diagnostic.message.contains("positive ASCII"));
        }
        assert!(error.span().end <= source.len());
    }
}
