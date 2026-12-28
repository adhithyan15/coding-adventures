//! Owned stage and semantic faults: no parser hooks, globals or allocator patch.
use super::*;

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
