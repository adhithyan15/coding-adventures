use coding_adventures_warrant_ir::sym::{
    verify_equivalence_artifact, verify_equivalence_artifact_with_limits, EquivalenceArtifactError,
    EquivalenceArtifactLimits, EquivalenceMiterKind, EquivalenceProofResult, Prover, SymMemory,
    SymVal,
};
use coding_adventures_warrant_ir::{
    BasicBlock, BinaryOp, BlockId, Function, Label, OverflowMode, VarId, WirExpr, WirInst,
    WirTerminator, WirType,
};

fn xor_cancel() -> Function {
    Function {
        name: "xor_cancel_artifact".into(),
        params: vec![
            (VarId::from("a"), WirType::U8, Label::PUBLIC),
            (VarId::from("b"), WirType::U8, Label::PUBLIC),
        ],
        return_type: WirType::U8,
        blocks: vec![BasicBlock {
            id: BlockId(0),
            instructions: vec![
                WirInst::Let {
                    var: VarId::from("tmp"),
                    ty: WirType::U8,
                    label: Label::PUBLIC,
                    expr: WirExpr::Binary {
                        op: BinaryOp::BitXor,
                        lhs: Box::new(WirExpr::Var(VarId::from("a"))),
                        rhs: Box::new(WirExpr::Var(VarId::from("b"))),
                    },
                },
                WirInst::Let {
                    var: VarId::from("result"),
                    ty: WirType::U8,
                    label: Label::PUBLIC,
                    expr: WirExpr::Binary {
                        op: BinaryOp::BitXor,
                        lhs: Box::new(WirExpr::Var(VarId::from("tmp"))),
                        rhs: Box::new(WirExpr::Var(VarId::from("b"))),
                    },
                },
            ],
            terminator: WirTerminator::Return(Some(WirExpr::Var(VarId::from("result")))),
        }],
        ranking_metric: None,
    }
}

#[test]
fn nontrivial_artifact_rechecks_from_exact_bytes() {
    let function = xor_cancel();
    let mut prover = Prover::new();
    let a = prover.executor.create_input_bits("a", 8);
    let b = prover.executor.create_input_bits("b", 8);
    let result = prover.prove_equivalence_with_artifact(
        &function,
        vec![SymVal::Bits(a), SymVal::Bits(b)],
        SymMemory::new(),
        |_aig, args, _memory| Ok(args[0].clone()),
    );
    let EquivalenceProofResult::Proved(artifact) = result else {
        panic!("expected proof artifact: {result:?}");
    };
    assert_eq!(artifact.miter_kind, EquivalenceMiterKind::BitBlasted);
    verify_equivalence_artifact(
        &function,
        &artifact.dimacs,
        EquivalenceMiterKind::BitBlasted,
        &artifact,
    )
    .unwrap();
}

#[test]
fn structural_false_artifact_is_distinguished_and_checked() {
    let function = Function {
        name: "identity".into(),
        params: vec![(VarId::from("x"), WirType::U8, Label::PUBLIC)],
        return_type: WirType::U8,
        blocks: vec![BasicBlock {
            id: BlockId(0),
            instructions: vec![],
            terminator: WirTerminator::Return(Some(WirExpr::Var(VarId::from("x")))),
        }],
        ranking_metric: None,
    };
    let mut prover = Prover::new();
    let x = prover.executor.create_input_bits("x", 8);
    let result = prover.prove_equivalence_with_artifact(
        &function,
        vec![SymVal::Bits(x)],
        SymMemory::new(),
        |_aig, args, _memory| Ok(args[0].clone()),
    );
    let EquivalenceProofResult::Proved(artifact) = result else {
        panic!("expected structural proof artifact: {result:?}");
    };
    assert_eq!(artifact.miter_kind, EquivalenceMiterKind::StructurallyFalse);
    verify_equivalence_artifact(
        &function,
        &artifact.dimacs,
        EquivalenceMiterKind::StructurallyFalse,
        &artifact,
    )
    .unwrap();
}

#[test]
fn wrong_or_mutated_obligation_and_bad_proofs_fail_closed() {
    let function = xor_cancel();
    let mut prover = Prover::new();
    let a = prover.executor.create_input_bits("a", 8);
    let b = prover.executor.create_input_bits("b", 8);
    let result = prover.prove_equivalence_with_artifact(
        &function,
        vec![SymVal::Bits(a), SymVal::Bits(b)],
        SymMemory::new(),
        |_aig, args, _memory| Ok(args[0].clone()),
    );
    let EquivalenceProofResult::Proved(artifact) = result else {
        panic!("expected proof artifact: {result:?}");
    };
    let mut other_function = function.clone();
    other_function.name.push_str("_other");
    assert_eq!(
        verify_equivalence_artifact(
            &other_function,
            &artifact.dimacs,
            EquivalenceMiterKind::BitBlasted,
            &artifact
        ),
        Err(EquivalenceArtifactError::WrongObligation)
    );
    let mut changed_formula = artifact.clone();
    changed_formula.dimacs.push('x');
    assert_eq!(
        verify_equivalence_artifact(
            &function,
            &artifact.dimacs,
            EquivalenceMiterKind::BitBlasted,
            &changed_formula
        ),
        Err(EquivalenceArtifactError::WrongObligation)
    );
    let mut changed_proof = artifact.clone();
    changed_proof.drat = "0\n".into();
    assert!(matches!(
        verify_equivalence_artifact(
            &function,
            &artifact.dimacs,
            EquivalenceMiterKind::BitBlasted,
            &changed_proof
        ),
        Err(EquivalenceArtifactError::KernelRejected(_))
    ));
    let mut wrong_kind = artifact.clone();
    wrong_kind.miter_kind = EquivalenceMiterKind::StructurallyFalse;
    assert_eq!(
        verify_equivalence_artifact(
            &function,
            &artifact.dimacs,
            EquivalenceMiterKind::BitBlasted,
            &wrong_kind
        ),
        Err(EquivalenceArtifactError::WrongMiterKind)
    );
}

#[test]
fn verifier_rejects_one_over_byte_limits_before_kernel_parsing() {
    let function = xor_cancel();
    let limits = EquivalenceArtifactLimits {
        max_function_encoding_bytes: 0,
        max_dimacs_bytes: 1,
        max_drat_bytes: 1,
        ..EquivalenceArtifactLimits::default()
    };
    let artifact = coding_adventures_warrant_ir::sym::EquivalenceProofArtifact {
        schema: "wir-equivalence-proof-v1".into(),
        obligation_identity: [0; 32],
        miter_kind: EquivalenceMiterKind::BitBlasted,
        function_encoding: "x".into(),
        dimacs: "x".into(),
        drat: "x".into(),
    };
    assert!(matches!(
        verify_equivalence_artifact_with_limits(
            &function,
            "x",
            EquivalenceMiterKind::BitBlasted,
            &artifact,
            limits,
        ),
        Err(EquivalenceArtifactError::LimitExceeded {
            resource: "function encoding",
            maximum: 0,
            actual: 1,
        })
    ));

    let limits = EquivalenceArtifactLimits {
        max_function_encoding_bytes: usize::MAX,
        max_dimacs_bytes: 1,
        max_drat_bytes: usize::MAX,
        ..EquivalenceArtifactLimits::default()
    };
    let artifact_with_long_formula = coding_adventures_warrant_ir::sym::EquivalenceProofArtifact {
        schema: "wir-equivalence-proof-v1".into(),
        obligation_identity: [0; 32],
        miter_kind: EquivalenceMiterKind::BitBlasted,
        function_encoding: String::new(),
        dimacs: "xx".into(),
        drat: String::new(),
    };
    assert!(matches!(
        verify_equivalence_artifact_with_limits(
            &function,
            "x",
            EquivalenceMiterKind::BitBlasted,
            &artifact_with_long_formula,
            limits,
        ),
        Err(EquivalenceArtifactError::LimitExceeded {
            resource: "artifact DIMACS",
            maximum: 1,
            actual: 2,
        })
    ));
    let limits = EquivalenceArtifactLimits {
        max_function_encoding_bytes: usize::MAX,
        max_dimacs_bytes: 1,
        max_drat_bytes: usize::MAX,
        ..EquivalenceArtifactLimits::default()
    };
    assert!(matches!(
        verify_equivalence_artifact_with_limits(
            &function,
            "xx",
            EquivalenceMiterKind::BitBlasted,
            &artifact,
            limits,
        ),
        Err(EquivalenceArtifactError::LimitExceeded {
            resource: "expected DIMACS",
            maximum: 1,
            actual: 2,
        })
    ));

    let limits = EquivalenceArtifactLimits {
        max_function_encoding_bytes: usize::MAX,
        max_dimacs_bytes: 1,
        max_drat_bytes: 1,
        ..EquivalenceArtifactLimits::default()
    };
    let mut artifact_with_long_proof = artifact;
    artifact_with_long_proof.drat = "xx".into();
    assert!(matches!(
        verify_equivalence_artifact_with_limits(
            &function,
            "x",
            EquivalenceMiterKind::BitBlasted,
            &artifact_with_long_proof,
            limits,
        ),
        Err(EquivalenceArtifactError::LimitExceeded {
            resource: "DRAT proof",
            maximum: 1,
            actual: 2,
        })
    ));
}

#[test]
fn expected_function_debug_formatting_is_bounded() {
    let function = xor_cancel();
    let artifact = coding_adventures_warrant_ir::sym::EquivalenceProofArtifact {
        schema: "wir-equivalence-proof-v1".into(),
        obligation_identity: [0; 32],
        miter_kind: EquivalenceMiterKind::BitBlasted,
        function_encoding: String::new(),
        dimacs: String::new(),
        drat: String::new(),
    };
    let limits = EquivalenceArtifactLimits {
        max_function_encoding_bytes: 1,
        max_dimacs_bytes: 1,
        max_drat_bytes: 1,
        ..EquivalenceArtifactLimits::default()
    };
    assert!(matches!(
        verify_equivalence_artifact_with_limits(
            &function,
            "",
            EquivalenceMiterKind::BitBlasted,
            &artifact,
            limits,
        ),
        Err(EquivalenceArtifactError::LimitExceeded {
            resource: "expected function encoding",
            maximum: 1,
            actual: 2,
        })
    ));
}

#[test]
fn streaming_preflight_caps_formula_and_proof_records_before_kernel_parse() {
    let function = xor_cancel();
    let encoding = format!("{function:#?}");
    let check = |dimacs: &str, drat: &str, limits: EquivalenceArtifactLimits| {
        let artifact = coding_adventures_warrant_ir::sym::EquivalenceProofArtifact {
            schema: "wir-equivalence-proof-v1".into(),
            obligation_identity: [0; 32],
            miter_kind: EquivalenceMiterKind::BitBlasted,
            function_encoding: encoding.clone(),
            dimacs: dimacs.into(),
            drat: drat.into(),
        };
        verify_equivalence_artifact_with_limits(
            &function,
            dimacs,
            EquivalenceMiterKind::BitBlasted,
            &artifact,
            limits,
        )
    };

    let limits = EquivalenceArtifactLimits {
        max_formula_clauses: 1,
        ..EquivalenceArtifactLimits::default()
    };
    assert!(matches!(
        check("p cnf 1 2\n1 0\n0\n", "0\n", limits),
        Err(EquivalenceArtifactError::LimitExceeded {
            resource: "declared DIMACS clauses",
            maximum: 1,
            actual: 2,
        })
    ));

    let limits = EquivalenceArtifactLimits {
        max_formula_literals: 0,
        ..EquivalenceArtifactLimits::default()
    };
    assert!(matches!(
        check("p cnf 1 1\n1 0\n", "0\n", limits),
        Err(EquivalenceArtifactError::LimitExceeded {
            resource: "DIMACS literals",
            maximum: 0,
            actual: 1,
        })
    ));

    let limits = EquivalenceArtifactLimits {
        max_proof_steps: 1,
        ..EquivalenceArtifactLimits::default()
    };
    assert!(matches!(
        check("p cnf 0 0\n", "0\n0\n", limits),
        Err(EquivalenceArtifactError::LimitExceeded {
            resource: "DRAT steps",
            maximum: 1,
            actual: 2,
        })
    ));

    let limits = EquivalenceArtifactLimits {
        max_proof_literals: 0,
        ..EquivalenceArtifactLimits::default()
    };
    assert!(matches!(
        check("p cnf 1 0\n", "1 0\n0\n", limits),
        Err(EquivalenceArtifactError::LimitExceeded {
            resource: "DRAT literals",
            maximum: 0,
            actual: 1,
        })
    ));

    assert!(matches!(
        check(
            "p cnf 1048577 0\n",
            "0\n",
            EquivalenceArtifactLimits::default()
        ),
        Err(EquivalenceArtifactError::LimitExceeded {
            resource: "declared DIMACS variables",
            maximum: drat_check::DEFAULT_MAX_VARS,
            actual: 1_048_577,
        })
    ));

    assert!(matches!(
        check(
            "p cnf 1 0 trailing\n",
            "0\n",
            EquivalenceArtifactLimits::default()
        ),
        Err(EquivalenceArtifactError::LimitExceeded {
            resource: "DIMACS header tokens",
            maximum: 4,
            actual: 5,
        })
    ));
}

#[test]
fn inequivalence_returns_counterexample_not_proof() {
    let function = Function {
        name: "wrong_sum".into(),
        params: vec![
            (VarId::from("a"), WirType::U8, Label::PUBLIC),
            (VarId::from("b"), WirType::U8, Label::PUBLIC),
        ],
        return_type: WirType::U8,
        blocks: vec![BasicBlock {
            id: BlockId(0),
            instructions: vec![WirInst::Let {
                var: VarId::from("sum"),
                ty: WirType::U8,
                label: Label::PUBLIC,
                expr: WirExpr::Binary {
                    op: BinaryOp::Add(OverflowMode::Wrap),
                    lhs: Box::new(WirExpr::Var(VarId::from("a"))),
                    rhs: Box::new(WirExpr::Var(VarId::from("b"))),
                },
            }],
            terminator: WirTerminator::Return(Some(WirExpr::Var(VarId::from("sum")))),
        }],
        ranking_metric: None,
    };
    let mut prover = Prover::new();
    let a = prover.executor.create_input_bits("a", 8);
    let b = prover.executor.create_input_bits("b", 8);
    let result = prover.prove_equivalence_with_artifact(
        &function,
        vec![SymVal::Bits(a), SymVal::Bits(b)],
        SymMemory::new(),
        |aig, args, _memory| {
            let left = args[0].to_bits()?;
            let right = args[1].to_bits()?;
            Ok(SymVal::Bits(bit_blaster::bv::xor(aig, &left, &right)))
        },
    );
    assert!(matches!(result, EquivalenceProofResult::Falsified { .. }));
}

#[test]
fn exhausted_solver_budget_has_no_artifact() {
    let config = coding_adventures_warrant_ir::SymbolicConfig {
        solver_conflict_budget: Some(0),
        ..coding_adventures_warrant_ir::SymbolicConfig::default()
    };
    let mut prover = Prover::with_config(config);
    let a = prover.executor.create_input_bits("a", 8);
    let b = prover.executor.create_input_bits("b", 8);
    let result = prover.prove_equivalence_with_artifact(
        &xor_cancel(),
        vec![SymVal::Bits(a), SymVal::Bits(b)],
        SymMemory::new(),
        |_aig, args, _memory| Ok(args[0].clone()),
    );
    assert!(matches!(result, EquivalenceProofResult::Unknown(_)));
}

#[test]
fn loop_cutoff_is_unknown_not_a_bounded_equivalence_proof() {
    let function = Function {
        name: "looping_branch".into(),
        params: vec![(VarId::from("loop"), WirType::Bool, Label::PUBLIC)],
        return_type: WirType::U8,
        blocks: vec![
            BasicBlock {
                id: BlockId(0),
                instructions: vec![],
                terminator: WirTerminator::Branch {
                    cond: WirExpr::Var(VarId::from("loop")),
                    then_block: BlockId(0),
                    else_block: BlockId(1),
                },
            },
            BasicBlock {
                id: BlockId(1),
                instructions: vec![],
                terminator: WirTerminator::Return(Some(WirExpr::ConstInt {
                    val: 0,
                    ty: WirType::U8,
                })),
            },
        ],
        ranking_metric: None,
    };
    let mut prover = Prover::with_config(coding_adventures_warrant_ir::SymbolicConfig {
        unroll_bound: 2,
        ..coding_adventures_warrant_ir::SymbolicConfig::default()
    });
    let loop_input = prover.executor.create_input_bits("loop", 1);
    let result = prover.prove_equivalence_with_artifact(
        &function,
        vec![SymVal::Bits(loop_input)],
        SymMemory::new(),
        |_aig, _args, _memory| Ok(SymVal::constant_bits(8, 0)),
    );
    assert!(matches!(result, EquivalenceProofResult::Unknown(_)));
}

#[test]
fn feasible_unreachable_branch_does_not_yield_complete_return_artifact() {
    let function = Function {
        name: "conditional_unreachable_artifact".into(),
        params: vec![(VarId::from("condition"), WirType::Bool, Label::PUBLIC)],
        return_type: WirType::Bool,
        blocks: vec![
            BasicBlock {
                id: BlockId(0),
                instructions: vec![],
                terminator: WirTerminator::Branch {
                    cond: WirExpr::Var(VarId::from("condition")),
                    then_block: BlockId(1),
                    else_block: BlockId(2),
                },
            },
            BasicBlock {
                id: BlockId(1),
                instructions: vec![],
                terminator: WirTerminator::Return(Some(WirExpr::ConstBool(true))),
            },
            BasicBlock {
                id: BlockId(2),
                instructions: vec![],
                terminator: WirTerminator::Unreachable,
            },
        ],
        ranking_metric: None,
    };
    let mut prover = Prover::with_config(coding_adventures_warrant_ir::SymbolicConfig {
        max_steps: 100,
        max_paths: 4,
        unroll_bound: 4,
        max_memory_bytes: 1024,
        solver_conflict_budget: Some(1000),
    });
    let condition = prover.executor.create_input_bool("condition");
    let mut spec_called = false;
    let result = prover.prove_equivalence_with_artifact(
        &function,
        vec![SymVal::Bool(condition)],
        SymMemory::new(),
        |_aig, _args, _memory| {
            spec_called = true;
            Ok(SymVal::constant_bool(true))
        },
    );
    assert!(
        matches!(result, EquivalenceProofResult::Unknown(_)),
        "got {result:?}"
    );
    assert!(
        !spec_called,
        "preflight must refuse before spec-builder AIG growth"
    );

    // The preflight is specific to the artifact API; legacy verdict semantics
    // remain unchanged for callers that still use the original API.
    let mut legacy = Prover::with_config(coding_adventures_warrant_ir::SymbolicConfig {
        max_steps: 100,
        max_paths: 4,
        unroll_bound: 4,
        max_memory_bytes: 1024,
        solver_conflict_budget: Some(1000),
    });
    let condition = legacy.executor.create_input_bool("condition");
    assert_eq!(
        legacy.prove_equivalence(
            &function,
            vec![SymVal::Bool(condition)],
            SymMemory::new(),
            |_aig, _args, _memory| Ok(SymVal::constant_bool(true)),
        ),
        coding_adventures_warrant_ir::VerificationVerdict::Proved
    );
}

#[test]
fn artifact_preflight_conservatively_checks_both_branch_edges() {
    let function = Function {
        name: "constant_branch_unreachable_artifact".into(),
        params: vec![],
        return_type: WirType::Bool,
        blocks: vec![
            BasicBlock {
                id: BlockId(0),
                instructions: vec![],
                terminator: WirTerminator::Branch {
                    cond: WirExpr::ConstBool(true),
                    then_block: BlockId(1),
                    else_block: BlockId(2),
                },
            },
            BasicBlock {
                id: BlockId(1),
                instructions: vec![],
                terminator: WirTerminator::Return(Some(WirExpr::ConstBool(true))),
            },
            BasicBlock {
                id: BlockId(2),
                instructions: vec![],
                terminator: WirTerminator::Unreachable,
            },
        ],
        ranking_metric: None,
    };
    let mut prover = Prover::new();
    let mut spec_called = false;
    let result = prover.prove_equivalence_with_artifact(
        &function,
        vec![],
        SymMemory::new(),
        |_aig, _args, _memory| {
            spec_called = true;
            Ok(SymVal::constant_bool(true))
        },
    );
    assert!(
        matches!(result, EquivalenceProofResult::Unknown(_)),
        "got {result:?}"
    );
    assert!(!spec_called);
}

#[test]
fn disconnected_unreachable_block_is_ignored_by_artifact_preflight() {
    let function = Function {
        name: "dead_unreachable_artifact".into(),
        params: vec![],
        return_type: WirType::Bool,
        blocks: vec![
            BasicBlock {
                id: BlockId(0),
                instructions: vec![],
                terminator: WirTerminator::Return(Some(WirExpr::ConstBool(true))),
            },
            BasicBlock {
                id: BlockId(1),
                instructions: vec![],
                terminator: WirTerminator::Unreachable,
            },
        ],
        ranking_metric: None,
    };
    let mut prover = Prover::with_config(coding_adventures_warrant_ir::SymbolicConfig {
        unroll_bound: 4,
        ..coding_adventures_warrant_ir::SymbolicConfig::default()
    });
    let result = prover.prove_equivalence_with_artifact(
        &function,
        vec![],
        SymMemory::new(),
        |_aig, _args, _memory| Ok(SymVal::constant_bool(true)),
    );
    let EquivalenceProofResult::Proved(artifact) = result else {
        panic!("expected complete return to prove despite disconnected dead block: {result:?}");
    };
    verify_equivalence_artifact(
        &function,
        &artifact.dimacs,
        EquivalenceMiterKind::StructurallyFalse,
        &artifact,
    )
    .unwrap();
}

#[test]
fn feasible_return_none_branch_is_refused_by_artifact_preflight() {
    let function = Function {
        name: "conditional_missing_return_artifact".into(),
        params: vec![(VarId::from("condition"), WirType::Bool, Label::PUBLIC)],
        return_type: WirType::Bool,
        blocks: vec![
            BasicBlock {
                id: BlockId(0),
                instructions: vec![],
                terminator: WirTerminator::Branch {
                    cond: WirExpr::Var(VarId::from("condition")),
                    then_block: BlockId(1),
                    else_block: BlockId(2),
                },
            },
            BasicBlock {
                id: BlockId(1),
                instructions: vec![],
                terminator: WirTerminator::Return(Some(WirExpr::ConstBool(true))),
            },
            BasicBlock {
                id: BlockId(2),
                instructions: vec![],
                terminator: WirTerminator::Return(None),
            },
        ],
        ranking_metric: None,
    };
    let mut prover = Prover::with_config(coding_adventures_warrant_ir::SymbolicConfig {
        unroll_bound: 4,
        ..coding_adventures_warrant_ir::SymbolicConfig::default()
    });
    let condition = prover.executor.create_input_bool("condition");
    let result = prover.prove_equivalence_with_artifact(
        &function,
        vec![SymVal::Bool(condition)],
        SymMemory::new(),
        |_aig, _args, _memory| Ok(SymVal::constant_bool(true)),
    );
    assert!(
        matches!(result, EquivalenceProofResult::Unknown(_)),
        "got {result:?}"
    );
}

#[test]
fn malformed_artifact_cfg_targets_and_duplicate_ids_fail_closed() {
    let with_missing_target = Function {
        name: "missing_cfg_target_artifact".into(),
        params: vec![],
        return_type: WirType::Bool,
        blocks: vec![BasicBlock {
            id: BlockId(0),
            instructions: vec![],
            terminator: WirTerminator::Jump(BlockId(7)),
        }],
        ranking_metric: None,
    };
    let with_duplicate_ids = Function {
        name: "duplicate_cfg_id_artifact".into(),
        params: vec![],
        return_type: WirType::Bool,
        blocks: vec![
            BasicBlock {
                id: BlockId(0),
                instructions: vec![],
                terminator: WirTerminator::Return(Some(WirExpr::ConstBool(true))),
            },
            BasicBlock {
                id: BlockId(0),
                instructions: vec![],
                terminator: WirTerminator::Unreachable,
            },
        ],
        ranking_metric: None,
    };
    for function in [with_missing_target, with_duplicate_ids] {
        let mut prover = Prover::with_config(coding_adventures_warrant_ir::SymbolicConfig {
            unroll_bound: 4,
            ..coding_adventures_warrant_ir::SymbolicConfig::default()
        });
        let mut spec_called = false;
        let result = prover.prove_equivalence_with_artifact(
            &function,
            vec![],
            SymMemory::new(),
            |_aig, _args, _memory| {
                spec_called = true;
                Ok(SymVal::constant_bool(true))
            },
        );
        assert!(
            matches!(result, EquivalenceProofResult::Unknown(_)),
            "got {result:?}"
        );
        assert!(!spec_called);
    }
}

#[test]
fn artifact_cfg_limit_is_checked_before_spec_builder() {
    const CFG_LIMIT: usize = 4_096;
    let blocks = (0..=CFG_LIMIT)
        .map(|id| BasicBlock {
            id: BlockId(id),
            instructions: vec![],
            terminator: WirTerminator::Return(Some(WirExpr::ConstBool(true))),
        })
        .collect();
    let function = Function {
        name: "oversized_cfg_artifact".into(),
        params: vec![],
        return_type: WirType::Bool,
        blocks,
        ranking_metric: None,
    };
    let mut prover = Prover::new();
    let mut spec_called = false;
    let result = prover.prove_equivalence_with_artifact(
        &function,
        vec![],
        SymMemory::new(),
        |_aig, _args, _memory| {
            spec_called = true;
            Ok(SymVal::constant_bool(true))
        },
    );
    assert!(
        matches!(result, EquivalenceProofResult::Unknown(_)),
        "got {result:?}"
    );
    assert!(!spec_called);
}

#[test]
fn complete_branching_returns_still_produce_recheckable_artifact() {
    let function = Function {
        name: "complete_branching_artifact".into(),
        params: vec![(VarId::from("condition"), WirType::Bool, Label::PUBLIC)],
        return_type: WirType::Bool,
        blocks: vec![
            BasicBlock {
                id: BlockId(0),
                instructions: vec![],
                terminator: WirTerminator::Branch {
                    cond: WirExpr::Var(VarId::from("condition")),
                    then_block: BlockId(1),
                    else_block: BlockId(2),
                },
            },
            BasicBlock {
                id: BlockId(1),
                instructions: vec![],
                terminator: WirTerminator::Return(Some(WirExpr::ConstBool(true))),
            },
            BasicBlock {
                id: BlockId(2),
                instructions: vec![],
                terminator: WirTerminator::Return(Some(WirExpr::ConstBool(true))),
            },
        ],
        ranking_metric: None,
    };
    let mut prover = Prover::with_config(coding_adventures_warrant_ir::SymbolicConfig {
        max_steps: 100,
        max_paths: 4,
        unroll_bound: 4,
        max_memory_bytes: 1024,
        solver_conflict_budget: Some(1000),
    });
    let condition = prover.executor.create_input_bool("condition");
    let result = prover.prove_equivalence_with_artifact(
        &function,
        vec![SymVal::Bool(condition)],
        SymMemory::new(),
        |_aig, _args, _memory| Ok(SymVal::constant_bool(true)),
    );
    let EquivalenceProofResult::Proved(artifact) = result else {
        panic!("expected complete branching returns to prove: {result:?}");
    };
    verify_equivalence_artifact(&function, &artifact.dimacs, artifact.miter_kind, &artifact)
        .unwrap();
}
