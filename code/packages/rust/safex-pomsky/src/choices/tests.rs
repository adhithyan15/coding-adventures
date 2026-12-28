//! Owned stage and semantic faults: no parser hooks, globals or allocator patch.
use super::*;
type StageEdit = fn(&mut GrammarASTNode, &[Token]);
type StageCase = (&'static str, &'static str, StageEdit);

#[test]
fn owned_broken_cst_ranges_kinds_and_storage_return_typed_refusals() {
    let options = ChoiceOptions::default();
    for fault in [Fault::BadCst, Fault::BadRange, Fault::BadKind] {
        let error = parse_rule("('a' | ['bc'])", &options, fault).err().unwrap();
        assert_eq!(error.category, Category::CoreRefusal);
    }
    for stage in [
        Storage::Semantic,
        Storage::Range,
        Storage::Ir,
        Storage::Edge,
    ] {
        let error =
            compile_rule("('a' | ['bc'])", &options, Fault::RefuseStorage(stage)).unwrap_err();
        assert_eq!(error.profile(), CHOICE_MATCH_PROFILE);
        assert_eq!(error.code(), "SFX-POM-016");
        assert!(error.to_string().contains("refused storage"));
        let ChoiceCompileError::Frontend(d) = error else {
            panic!("owned stage refusal")
        };
        assert_eq!(
            d.phase,
            match stage {
                Storage::Semantic | Storage::Range => Phase::Decoding,
                Storage::Ir | Storage::Edge => Phase::Lowering,
            }
        );
    }
    assert!(matches!(
        compile_rule("('a' | 'b')", &options, Fault::BadIrChild),
        Err(ChoiceCompileError::Core(_))
    ));
}

#[test]
fn owned_wrong_union_dropped_arm_and_scope_have_independent_witnesses() {
    let options = ChoiceOptions::default();
    let sound = compile_rule("['b']", &options, Fault::Sound).unwrap();
    let broken = compile_rule("['b']", &options, Fault::WrongUnion).unwrap();
    assert_eq!(sound.find("!"), Ok(None));
    assert_eq!(broken.find("!"), Ok(Some(0..1)));
    let source = "('a' | 'b' | 'c')";
    assert_eq!(
        compile_rule(source, &options, Fault::Sound)
            .unwrap()
            .find("c"),
        Ok(Some(0..1))
    );
    assert_eq!(
        compile_rule(source, &options, Fault::DropArm)
            .unwrap()
            .find("c"),
        Ok(None)
    );
    assert_eq!(
        compile_rule("'a'", &options, Fault::Sound)
            .unwrap()
            .find("xa"),
        Ok(None)
    );
    assert_eq!(
        compile_rule("'a'", &options, Fault::WrongScope)
            .unwrap()
            .find("xa"),
        Ok(Some(1..2))
    );
}

#[test]
fn omitted_global_guards_are_detected_at_composed_boundaries() {
    let mut options = ChoiceOptions::default();
    options.limits.max_branch_arms = 2;
    let source = "('a' | 'b') ('c' | 'd')";
    assert!(compile_rule(source, &options, Fault::Sound).is_err());
    assert_eq!(
        compile_rule(source, &options, Fault::IgnoreArms)
            .unwrap()
            .find("ac"),
        Ok(Some(0..2))
    );
    let mut options = ChoiceOptions::default();
    options.cpu.max_translation_work = 0;
    assert!(compile_rule("'a'", &options, Fault::Sound).is_err());
    assert!(compile_rule("'a'", &options, Fault::IgnoreWork).is_ok());
    let mut options = ChoiceOptions::default();
    options.limits.max_semantic_storage_bytes = 0;
    assert!(compile_rule("'a'", &options, Fault::Sound).is_err());
    assert!(compile_rule("'a'", &options, Fault::IgnoreSemanticStorage).is_ok());
    let mut options = ChoiceOptions::default();
    options.cpu.max_ir_nodes = 1;
    assert!(compile_rule("'a'", &options, Fault::Sound).is_err());
    assert!(compile_rule("'a'", &options, Fault::IgnoreIrNodes).is_ok());
}

#[test]
fn hand_priced_single_literal_storage_nodes_and_work_are_exact() {
    // One Literal, one root Sequence and one sequence child slot. Raw storage
    // conservatively prices both quotes, while moved IR data contain one byte.
    let semantic = 3 * size_of::<ChoiceExpression>() + 3;
    let ir = 2 * size_of::<Node>() + size_of::<NodeId>() + 1;
    let mut options = ChoiceOptions::default();
    options.limits.max_semantic_nodes = 2;
    options.limits.max_semantic_storage_bytes = semantic;
    options.limits.max_ir_storage_bytes = ir;
    options.cpu.max_ir_nodes = 2;
    // Two guard tokens; sequence/term/literal/take/raw/node visits=9 more;
    // whole IR admission nodes/edge=3 and lowering nodes=2: total16.
    options.cpu.max_translation_work = 16;
    compile_choices("'a'", &options).unwrap();
    for (kind, bound) in [(0, semantic - 1), (1, ir - 1), (2, 15), (3, 1)] {
        let mut narrowed = options;
        match kind {
            0 => narrowed.limits.max_semantic_storage_bytes = bound,
            1 => narrowed.limits.max_ir_storage_bytes = bound,
            2 => narrowed.cpu.max_translation_work = bound,
            _ => narrowed.limits.max_semantic_nodes = bound,
        }
        assert!(compile_choices("'a'", &narrowed).is_err());
    }
}

#[test]
fn insufficient_whole_emission_work_precedes_owned_ir_and_edge_storage_refusal() {
    for stage in [Storage::Ir, Storage::Edge] {
        let mut options = ChoiceOptions::default();
        options.cpu.max_translation_work = 15;
        let error = compile_rule("'a'", &options, Fault::RefuseStorage(stage)).unwrap_err();
        let ChoiceCompileError::Frontend(d) = error else {
            panic!("frontend work admission")
        };
        assert_eq!(
            d.category,
            Category::AnalysisLimit,
            "work must refuse before any candidate allocation"
        );
        assert_eq!(d.code, "SFX-POM-015");
        assert_eq!(d.phase, Phase::Lowering);
        options.cpu.max_translation_work = 16;
        let error = compile_rule("'a'", &options, Fault::RefuseStorage(stage)).unwrap_err();
        let ChoiceCompileError::Frontend(d) = error else {
            panic!("owned storage refusal")
        };
        assert_eq!(d.category, Category::CoreRefusal);
        assert_eq!(d.code, "SFX-POM-016");
        assert_eq!(d.phase, Phase::Lowering);
    }
}

#[test]
fn every_source_and_class_ledger_remains_global_and_typed() {
    let source = "(['a'] | 'b') (['c'] | 'd')";
    for kind in 0..7 {
        let mut options = ChoiceOptions::default();
        match kind {
            0 => options.cpu.source.max_source_bytes = 2,
            1 => options.cpu.source.max_pieces = 1,
            2 => options.cpu.source.max_descriptor_bytes = 0,
            3 => options.cpu.source.max_coordinate_work = 0,
            4 => options.cpu.source.max_literal_bytes = 3,
            5 => options.cpu.max_class_items = 1,
            _ => options.cpu.max_class_ranges = 1,
        }
        let error = compile_choices(source, &options).unwrap_err();
        assert_eq!(error.profile(), CHOICE_MATCH_PROFILE);
        assert!(error.span().end <= source.len());
        let ChoiceCompileError::Frontend(d) = error else {
            panic!("frontend budget")
        };
        assert_eq!(d.category, Category::AnalysisLimit);
    }
    let source = "('é' | 'ab')";
    let mut options = ChoiceOptions::default();
    options.cpu.source.max_literal_bytes = 3;
    assert!(compile_choices(source, &options).is_err());
    options.cpu.source.max_literal_bytes = 4;
    compile_choices(source, &options).unwrap();
}

#[test]
fn limit_phases_identify_preparse_semantic_and_ir_admission_stages() {
    for (kind, phase) in [
        (0, Phase::Admission),
        (1, Phase::Decoding),
        (2, Phase::Lowering),
    ] {
        let mut options = ChoiceOptions::default();
        match kind {
            0 => options.limits.max_group_depth = 0,
            1 => options.limits.max_semantic_storage_bytes = 0,
            _ => options.cpu.max_ir_nodes = 1,
        }
        let error = compile_choices("('a')", &options).unwrap_err();
        let ChoiceCompileError::Frontend(d) = error else {
            panic!("frontend stage")
        };
        assert_eq!(d.phase, phase);
        assert_eq!(d.category, Category::AnalysisLimit);
    }
}

/// The collaborator returns owned CST values. Mutate only that owned result,
/// then exercise the consumer directly; no provider/global state is changed.
fn altered_stage(
    source: &str,
    target: &str,
    edit: impl FnOnce(&mut GrammarASTNode, &[Token]),
) -> Diagnostic {
    fn find<'a>(node: &'a mut GrammarASTNode, name: &str) -> Option<&'a mut GrammarASTNode> {
        if node.rule_name == name {
            return Some(node);
        }
        for child in &mut node.children {
            if let ASTNodeOrToken::Node(child) = child {
                if let Some(found) = find(child, name) {
                    return Some(found);
                }
            }
        }
        None
    }
    let snapshot = GrammarLexer::tokenize_source_with_ranges(
        source,
        &_choice_tokens::token_grammar(),
        LexicalLimits::default(),
    )
    .unwrap();
    let mut spans = vec![0..0; snapshot.tokens().len()];
    for piece in snapshot.pieces() {
        if let LexicalPieceKind::Token(i) | LexicalPieceKind::Eof(i) = piece.kind {
            spans[i] = piece.range.start.byte_offset..piece.range.end.byte_offset;
        }
    }
    let tokens = snapshot.into_tokens();
    let mut root = GrammarParser::new(tokens.clone(), _choice_grammar::parser_grammar())
        .with_max_depth(128)
        .parse()
        .unwrap();
    edit(find(&mut root, target).unwrap(), &tokens);
    let options = ChoiceOptions::default();
    let mut ledger = Ledger::new(&options, Fault::Sound);
    ledger.phase = Phase::Decoding;
    let mut converter = Converter {
        source,
        tokens: &tokens,
        spans: &spans,
        at: 0,
        ledger,
    };
    let ASTNodeOrToken::Node(sequence) = &root.children[0] else {
        panic!("authored root")
    };
    converter.sequence(sequence).unwrap_err()
}

#[test]
fn malformed_owned_inner_stage_shapes_are_refused_before_becoming_ir() {
    let token = |node: &mut GrammarASTNode, tokens: &[Token]| {
        node.children[0] = ASTNodeOrToken::Token(tokens[0].clone());
    };
    let cases: [StageCase; 12] = [
        ("'a'", "sequence", |n, _| n.children.clear()),
        ("'a'", "sequence", |n, t| {
            n.children[0] = ASTNodeOrToken::Token(t[0].clone())
        }),
        ("'a'", "term", |n, _| n.children.clear()),
        ("'a'", "term", token),
        ("'a'", "literal", |n, _| n.children.clear()),
        ("'a'", "literal", |n, t| {
            let mut bad = t[0].clone();
            bad.type_name = Some("UNKNOWN".into());
            n.children[0] = ASTNodeOrToken::Token(bad);
        }),
        ("('a')", "group", |n, _| {
            n.children.pop();
        }),
        ("('a')", "group", |n, t| {
            n.children[1] = ASTNodeOrToken::Token(t[0].clone())
        }),
        ("['a']", "ascii_set", |n, _| n.children.clear()),
        ("['a']", "ascii_set", |n, t| {
            n.children[1] = ASTNodeOrToken::Token(t[0].clone())
        }),
        ("['a']", "set_item", |n, _| n.children.clear()),
        ("['a']", "set_item", token),
    ];
    for (source, target, edit) in cases {
        let d = altered_stage(source, target, edit);
        assert_eq!(d.category, Category::CoreRefusal);
        assert_eq!(d.phase, Phase::Decoding);
    }
    let d = altered_stage("['a'-'c']", "set_item", |n, t| {
        n.children[2] = ASTNodeOrToken::Token(t[0].clone())
    });
    assert_eq!(d.category, Category::CoreRefusal);
    let d = altered_stage("'a'", "literal", |n, _| {
        let child = n.clone();
        n.children[0] = ASTNodeOrToken::Node(child);
    });
    assert_eq!(d.category, Category::CoreRefusal);
    let d = altered_stage("'a'", "literal", |n, _| n.rule_name = "UNKNOWN".into());
    assert_eq!(d.category, Category::CoreRefusal);
}

#[test]
fn public_choice_contracts_cover_scopes_widths_refusals_and_core_metadata() {
    for scope in [Scope::WholeText, Scope::AtStart, Scope::Search] {
        let mut options = ChoiceOptions::default();
        options.cpu.scope = scope;
        let source = "(('é' | 'ab') ['a'-'c' '_'])";
        let syntax = parse_choices(source, &options).unwrap();
        assert_eq!(syntax.byte_width, 3);
        let compiled = compile_choices(source, &options).unwrap();
        assert_eq!(compiled.translation().scope, scope);
        assert_eq!(compiled.find("éa"), Ok(Some(0..3)));
        assert_eq!(compiled.is_match("ab_"), Ok(true));
        assert_eq!(
            compiled.find("λab_!"),
            if scope == Scope::Search {
                Ok(Some(2..5))
            } else {
                Ok(None)
            }
        );
    }
    for source in [
        "(['é'])",
        "(['ab'-'z'])",
        "(['a'-'é'])",
        "(['a'-'a'])",
        "(['z'-'a'])",
        "(['\n'-'\u{e}'])",
        "('a' | '')",
        "(\"\\q\")",
    ] {
        assert!(parse_choices(source, &ChoiceOptions::default()).is_err());
    }
    let error =
        compile_rule("('a' | 'b')", &ChoiceOptions::default(), Fault::BadIrChild).unwrap_err();
    assert!(matches!(&error, ChoiceCompileError::Core(_)));
    assert!(!error.code().is_empty());
    assert!(!error.to_string().is_empty());
    assert!(error.span().end <= 11);
    assert_eq!(error.profile(), CHOICE_MATCH_PROFILE);
}

#[test]
fn public_syntax_depth_byte_boundary_and_translation_contracts_are_typed() {
    for source in ["", "(", "('a' |)", "'a' | 'b'"] {
        let d = parse_choices(source, &ChoiceOptions::default()).unwrap_err();
        assert_eq!(d.phase, Phase::Parsing);
        assert_eq!(d.category, Category::NotImplemented);
    }
    let mut options = ChoiceOptions::default();
    options.cpu.source.max_parser_depth = 1;
    let d = parse_choices("('a')", &options).unwrap_err();
    assert_eq!(d.phase, Phase::Parsing);
    assert_eq!(d.code, "SFX-POM-007");
    let mut options = ChoiceOptions::default();
    options.cpu.source.max_source_bytes = 2;
    let d = parse_choices("'é'", &options).unwrap_err();
    assert_eq!(d.span, 1..1);
    assert_eq!(d.phase, Phase::Admission);
    let d = parse_choices("('é' | 'a')", &ChoiceOptions::default()).unwrap_err();
    assert_eq!(d.code, "SFX-POM-014");
    assert_eq!(d.phase, Phase::Decoding);
    let mut options = ChoiceOptions::default();
    options.limits.max_semantic_nodes = 1;
    let d = parse_choices("'a' 'b'", &options).unwrap_err();
    assert_eq!(d.phase, Phase::Decoding);
    let candidate = translate_choices("'a'", &ChoiceOptions::default()).unwrap();
    assert_eq!(candidate.pattern.nodes.len(), 2);
    assert_eq!(candidate.profile, CHOICE_MATCH_PROFILE);
    assert_eq!(
        compile_choices("'a'", &ChoiceOptions::default())
            .unwrap()
            .checked()
            .is_match("a"),
        Ok(true)
    );
}

#[test]
fn owned_empty_buffers_missing_descriptors_and_counter_overflow_fail_closed() {
    let mut options = ChoiceOptions::default();
    options.limits.max_branch_arms = 2;
    let mut ledger = Ledger::new(&options, Fault::Sound);
    ledger.phase = Phase::Decoding;
    assert!(ledger.arms(3, 0..0).is_err());
    ledger.arms = usize::MAX;
    assert!(ledger.arms(1, 0..0).is_err());
    let expr = ChoiceExpression {
        kind: ChoiceExpressionKind::Literal("a".into()),
        span: 0..1,
    };
    assert_eq!(
        ledger
            .push(&mut Vec::new(), expr.clone())
            .unwrap_err()
            .category,
        Category::CoreRefusal
    );
    let snapshot = GrammarLexer::tokenize_source_with_ranges(
        "'a'",
        &_choice_tokens::token_grammar(),
        LexicalLimits::default(),
    )
    .unwrap();
    let d = guard(snapshot.tokens(), &[], &mut ledger).unwrap_err();
    assert_eq!(d.category, Category::CoreRefusal);
    assert_eq!(d.phase, Phase::Admission);
    let mut ledger = Ledger::new(&options, Fault::Sound);
    ledger.work = usize::MAX;
    assert!(ledger.charge(1, 0..0).is_err());
    let mut ledger = Ledger::new(&options, Fault::Sound);
    ledger.storage = usize::MAX;
    assert!(ledger.bytes(1, 0..0).is_err());
    let mut ledger = Ledger::new(&options, Fault::Sound);
    ledger.nodes = usize::MAX;
    assert!(ledger.node(0..0).is_err());
    let mut ledger = Ledger::new(&options, Fault::Sound);
    ledger.phase = Phase::Lowering;
    assert!(ir_size(
        &expr,
        &mut IrSize {
            nodes: usize::MAX,
            bytes: 0
        },
        &mut ledger
    )
    .is_err());
    assert!(ir_size(
        &expr,
        &mut IrSize {
            nodes: 0,
            bytes: usize::MAX
        },
        &mut ledger
    )
    .is_err());
}
