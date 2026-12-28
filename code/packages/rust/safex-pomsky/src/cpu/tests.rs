use super::*;
use safex_vm::{DiagnosticId, ExecutionBackend, Ir};

#[test]
fn literal_source_spans_scope_and_foreign_policies_survive_the_checked_boundary() {
    let source = "'a' # trivia\n\"b🙂\"";
    let compiled = compile(source, &Options::default()).unwrap();
    let ir = &compiled.translation().pattern;
    assert_eq!(compiled.translation().scope, Scope::WholeText);
    assert_eq!(ir.nodes.len(), 3);
    assert_eq!(ir.nodes[0].span, Span { start: 0, end: 3 });
    assert_eq!(
        ir.nodes[1].span,
        Span {
            start: source.find('"').unwrap(),
            end: source.len()
        }
    );
    assert_eq!(
        ir.nodes[2].span,
        Span {
            start: 0,
            end: source.len()
        }
    );
    assert!(
        matches!(&ir.nodes[2].kind, NodeKind::Seq(children) if children == &[NodeId(0), NodeId(1)])
    );
    assert_eq!(
        compiled.checked().policies().ambiguity,
        AmbiguityPolicy::Report
    );
    assert_eq!(
        compiled.checked().policies().match_policy,
        MatchPolicy::LeftmostFirst
    );
    assert_eq!(compiled.checked().policies().scope, ScopePolicy::Api);
    assert_eq!(Policies::default().ambiguity, AmbiguityPolicy::Reject);
    assert_eq!(
        compiled.checked().execution_info().backend(),
        ExecutionBackend::Reference
    );
    assert_eq!(compiled.find("ab🙂"), Ok(Some(0..6)));
}

#[test]
fn syntax_semantic_node_and_core_budgets_remain_separate_refusals() {
    for (source, options, code) in [
        (
            "'a'",
            Options {
                max_ir_nodes: 0,
                ..Options::default()
            },
            "SFX-POM-009",
        ),
        (
            "'a' 'b'",
            Options {
                max_ir_nodes: 2,
                ..Options::default()
            },
            "SFX-POM-009",
        ),
        ("''", Options::default(), "SFX-POM-010"),
        ("'a' ''", Options::default(), "SFX-POM-010"),
        ("'a' *", Options::default(), "SFX-POM-003"),
        ("'open", Options::default(), "SFX-POM-005"),
        (
            "'aa'",
            Options {
                source: SourceLimits {
                    max_literal_bytes: 1,
                    ..SourceLimits::default()
                },
                max_ir_nodes: 0,
                ..Options::default()
            },
            "SFX-POM-006",
        ),
    ] {
        let error = compile(source, &options).unwrap_err();
        assert_eq!(error.code(), code);
        assert_eq!(error.profile(), MATCH_PROFILE);
        assert!(error.span().end <= source.len());
        assert!(error.to_string().contains(code));
    }
    for max_ir_nodes in [3, usize::MAX] {
        compile(
            "'a' 'b'",
            &Options {
                max_ir_nodes,
                ..Options::default()
            },
        )
        .unwrap();
    }
    for vm in [
        Limits {
            max_ast_nodes: 1,
            ..Limits::default()
        },
        Limits {
            max_instructions: 0,
            ..Limits::default()
        },
        Limits {
            max_compile_steps: 0,
            ..Limits::default()
        },
        Limits {
            max_program_bytes: 0,
            ..Limits::default()
        },
        Limits {
            max_vm_workspace_bytes: 0,
            ..Limits::default()
        },
    ] {
        let error = compile(
            "'a' 'b'",
            &Options {
                vm,
                ..Options::default()
            },
        )
        .unwrap_err();
        assert!(matches!(error, CompileError::Core(_)), "{error}");
        assert!(error.to_string().contains(error.code()));
        assert_eq!(error.profile(), MATCH_PROFILE);
    }
}

fn independent(literal: &str, scope: Scope, limits: Limits) -> CheckedPattern {
    let mut ir = Ir::new();
    let root = ir.literal(literal);
    let mut pattern = ir.finish(root, scope.extent());
    pattern.policies = Policies {
        match_policy: MatchPolicy::LeftmostFirst,
        ambiguity: AmbiguityPolicy::Report,
        scope: ScopePolicy::Api,
        ..Policies::default()
    };
    CheckedPattern::compile(&pattern, limits).unwrap()
}

#[test]
fn runtime_errors_and_successful_usage_match_an_independently_built_literal() {
    for scope in [Scope::WholeText, Scope::AtStart, Scope::Search] {
        for work in 0..=12 {
            for decode in 0..=7 {
                let limits = Limits {
                    max_match_steps: work,
                    max_decode_steps: decode,
                    ..Limits::default()
                };
                let got = compile(
                    "'a' \"b🙂\"",
                    &Options {
                        scope,
                        vm: limits,
                        ..Options::default()
                    },
                )
                .unwrap();
                let expected = independent("ab🙂", scope, limits);
                for text in ["", "a", "ab🙂", "xab🙂!", "ab🙂!", "abλ", "λab🙂"] {
                    assert_eq!(
                        got.checked().find_with_usage(text),
                        expected.find_with_usage(text)
                    );
                    assert_eq!(
                        got.checked().is_match_with_usage(text),
                        expected.is_match_with_usage(text)
                    );
                }
            }
        }
    }
    for vm in [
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
        Limits {
            max_live_threads: 0,
            ..Limits::default()
        },
        Limits {
            max_result_bytes: 0,
            ..Limits::default()
        },
    ] {
        let compiled = compile(
            "'ab'",
            &Options {
                vm,
                ..Options::default()
            },
        )
        .unwrap();
        assert!(compiled.find("ab").is_err());
        assert_eq!(compiled.is_match("ab").is_ok(), vm.max_result_bytes == 0);
    }
}

#[test]
fn owned_lowering_faults_are_detected_and_malformed_ir_cannot_be_executed() {
    let options = Options::default();
    let sound = compile_rule("'a' 'b'", &options, Rule::Sound).unwrap();
    let reordered = compile_rule("'a' 'b'", &options, Rule::ReverseSequence).unwrap();
    assert_ne!(sound.find("ab"), reordered.find("ab"));
    let wrong_scope = compile_rule("'ab'", &options, Rule::WrongScope).unwrap();
    assert_ne!(sound.find("xab"), wrong_scope.find("xab"));
    let tight = Options {
        max_ir_nodes: 2,
        ..options
    };
    assert!(translate_rule("'a' 'b'", &tight, Rule::Sound).is_err());
    assert!(translate_rule("'a' 'b'", &tight, Rule::OmitBudget).is_ok());
    for rule in [Rule::RefuseStorage, Rule::RefuseSequenceStorage] {
        let error = compile_rule("'a' 'b'", &options, rule).unwrap_err();
        assert_eq!(error.code(), "SFX-POM-008");
    }
    let error = compile_rule("'a' 'b'", &options, Rule::BadChild).unwrap_err();
    assert!(matches!(error, CompileError::Core(ref core) if core.id == DiagnosticId::MalformedIr));
    // Public candidate IR never carries permission to execute. Deliberately
    // mutating it must still be rejected by the same checked constructor.
    let mut proposed = translate("'a'", &options).unwrap().pattern;
    proposed.ir_version += 1;
    assert_eq!(
        CheckedPattern::compile(&proposed, options.vm)
            .unwrap_err()
            .id,
        DiagnosticId::UnknownVersion
    );
}

#[test]
fn carriage_return_emission_is_local_to_each_foreign_literal_and_preserves_source_spans() {
    let options = Options::default();
    for (source, expected) in [
        ("'a\r\nb'", "a\nb"),
        ("'a\r\rb'", "a\n\rb"),
        ("'a\r''\nb'", "a\n\nb"),
        ("'a\r🙂b'", "a\n🙂b"),
        ("'a\r\r\rb'", "a\n\r\nb"),
        ("'a' #comment\r'b'", "a"),
    ] {
        let compiled = compile(source, &options).unwrap();
        assert_eq!(compiled.find(expected), Ok(Some(0..expected.len())));
        assert_eq!(compiled.translation().pattern.nodes[0].span.start, 0);
        assert_eq!(
            compiled
                .translation()
                .pattern
                .nodes
                .last()
                .unwrap()
                .span
                .end,
            source.find('#').map_or(source.len(), |_| 3)
        );
    }
    let source = "'a\r\rb'";
    let good = compile_rule(source, &options, Rule::Sound).unwrap();
    for fault in [Rule::OmitCrEmission, Rule::AllCrAsLf] {
        let wrong = compile_rule(source, &options, fault).unwrap();
        assert_ne!(good.find("a\n\rb"), wrong.find("a\n\rb"));
    }
    assert_eq!(
        compile_rule("'a'", &options, Rule::BadUtf8)
            .unwrap_err()
            .code(),
        "SFX-POM-008"
    );
}

#[test]
fn class_candidates_never_bypass_the_whole_checked_ir_boundary() {
    let options = Options::default();
    let error = compile_rule("['a'] ['b']", &options, Rule::BadChild).unwrap_err();
    assert!(matches!(error,CompileError::Core(ref e) if e.id==DiagnosticId::MalformedIr));
    let mut proposed = translate("['a'-'z']", &options).unwrap().pattern;
    let NodeKind::Set { ranges } = &mut proposed.nodes[0].kind else {
        panic!("set expected")
    };
    ranges.push((97, 100));
    assert!(CheckedPattern::compile(&proposed, options.vm).is_err());
    let source = "['a'] ['b']";
    // Conversion and lowering have one monotone work allowance. Locate its
    // public acceptance threshold without sharing a cost formula with it.
    let mut low = 0;
    let mut high = 2000;
    assert!(translate(
        source,
        &Options {
            max_translation_work: high,
            ..options
        }
    )
    .is_ok());
    while low + 1 < high {
        let middle = (low + high) / 2;
        if translate(
            source,
            &Options {
                max_translation_work: middle,
                ..options
            },
        )
        .is_ok()
        {
            high = middle;
        } else {
            low = middle;
        }
    }
    assert!(translate(
        source,
        &Options {
            max_translation_work: high,
            ..options
        }
    )
    .is_ok());
    assert!(translate(
        source,
        &Options {
            max_translation_work: low,
            ..options
        }
    )
    .is_err());
}
