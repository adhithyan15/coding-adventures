use bit_blaster::{aig::Aig, bv::BitVec};
use coding_adventures_warrant_ir::sym::{
    verify_equivalence_artifact, verify_equivalence_artifact_with_limits, EquivalenceArtifactError,
    EquivalenceArtifactLimits, EquivalenceMiterKind, EquivalenceProofResult,
    ExpectedObligationResult, Prover, SymAlloc, SymMemory, SymVal,
};
use coding_adventures_warrant_ir::{
    BasicBlock, BinaryOp, BlockId, Function, Label, OverflowMode, ProvenanceId, VarId, WirExpr,
    WirInst, WirTerminator, WirType,
};
use std::cell::Cell;
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

fn return_argument(name: &str, ty: WirType) -> Function {
    Function {
        name: "return_argument".into(),
        params: vec![(VarId::from(name), ty.clone(), Label::PUBLIC)],
        return_type: ty,
        blocks: vec![BasicBlock {
            id: BlockId(0),
            instructions: vec![],
            terminator: WirTerminator::Return(Some(WirExpr::Var(VarId::from(name)))),
        }],
        ranking_metric: None,
    }
}

fn no_argument_constant() -> Function {
    Function {
        name: "constant_result".into(),
        params: vec![],
        return_type: WirType::U8,
        blocks: vec![BasicBlock {
            id: BlockId(0),
            instructions: vec![],
            terminator: WirTerminator::Return(Some(WirExpr::ConstInt {
                val: 0,
                ty: WirType::U8,
            })),
        }],
        ranking_metric: None,
    }
}

fn assert_foreign_argument_refused(function: Function, value: SymVal) {
    let called = Cell::new(false);
    let mut builder = Prover::new();
    let result = catch_unwind(AssertUnwindSafe(|| {
        builder.build_expected_equivalence_obligation(
            &function,
            vec![value.clone()],
            SymMemory::new(),
            |_aig, args, _memory| {
                called.set(true);
                Ok(args[0].clone())
            },
        )
    }));
    let expected_refused = matches!(result, Ok(ExpectedObligationResult::Unknown(_)));
    let expected_called = called.get();

    called.set(false);
    let mut producer = Prover::new();
    let result = catch_unwind(AssertUnwindSafe(|| {
        producer.prove_equivalence_with_artifact(
            &function,
            vec![value],
            SymMemory::new(),
            |_aig, args, _memory| {
                called.set(true);
                Ok(args[0].clone())
            },
        )
    }));
    let producer_refused = matches!(result, Ok(EquivalenceProofResult::Unknown(_)));
    let producer_called = called.get();
    assert!(
        expected_refused && !expected_called && producer_refused && !producer_called,
        "foreign argument edge results: expected={expected_refused}, expected callback={expected_called}, producer={producer_refused}, producer callback={producer_called}"
    );
}

#[test]
fn expected_obligation_apis_reject_out_of_range_argument_edges_before_callback() {
    let mut foreign = Aig::new();
    for _ in 0..32 {
        foreign.input();
    }
    let bool_edge = foreign.input();
    assert_foreign_argument_refused(
        return_argument("flag", WirType::Bool),
        SymVal::Bool(bool_edge),
    );

    let mut foreign = Aig::new();
    for _ in 0..32 {
        foreign.input();
    }
    let bits = BitVec::input(&mut foreign, 8);
    assert_foreign_argument_refused(return_argument("value", WirType::U8), SymVal::Bits(bits));
}

#[test]
fn expected_obligation_apis_reject_out_of_range_initial_memory_edges_before_callback() {
    let mut foreign = Aig::new();
    for _ in 0..32 {
        foreign.input();
    }
    let byte = BitVec::input(&mut foreign, 8);
    let provenance = ProvenanceId(1);
    let memory = SymMemory {
        allocations: HashMap::from([(
            provenance,
            SymAlloc {
                base: provenance,
                size: 1,
                bytes: vec![byte],
            },
        )]),
        next_prov: 1,
    };
    let called = Cell::new(false);
    let mut builder = Prover::new();
    let result = catch_unwind(AssertUnwindSafe(|| {
        builder.build_expected_equivalence_obligation(
            &no_argument_constant(),
            vec![],
            memory.clone(),
            |_aig, _args, _memory| {
                called.set(true);
                Ok(SymVal::constant_bits(8, 0))
            },
        )
    }));
    let expected_refused = matches!(result, Ok(ExpectedObligationResult::Unknown(_)));
    let expected_called = called.get();

    called.set(false);
    let mut producer = Prover::new();
    let result = catch_unwind(AssertUnwindSafe(|| {
        producer.prove_equivalence_with_artifact(
            &no_argument_constant(),
            vec![],
            memory,
            |_aig, _args, _memory| {
                called.set(true);
                Ok(SymVal::constant_bits(8, 0))
            },
        )
    }));
    let producer_refused = matches!(result, Ok(EquivalenceProofResult::Unknown(_)));
    let producer_called = called.get();
    assert!(
        expected_refused && !expected_called && producer_refused && !producer_called,
        "foreign memory edge results: expected={expected_refused}, expected callback={expected_called}, producer={producer_refused}, producer callback={producer_called}"
    );
}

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
fn solver_free_builder_matches_producer_formula_and_is_deterministic() {
    let function = xor_cancel();
    let config = coding_adventures_warrant_ir::SymbolicConfig {
        solver_conflict_budget: Some(0),
        ..coding_adventures_warrant_ir::SymbolicConfig::default()
    };
    let mut builder = Prover::with_config(config.clone());
    let a = builder.executor.create_input_bits("a", 8);
    let b = builder.executor.create_input_bits("b", 8);
    let built = builder.build_expected_equivalence_obligation(
        &function,
        vec![SymVal::Bits(a), SymVal::Bits(b)],
        SymMemory::new(),
        |_aig, args, _memory| Ok(args[0].clone()),
    );
    let ExpectedObligationResult::Built(expected) = built else {
        panic!("expected solver-free obligation: {built:?}");
    };
    assert_eq!(expected.miter_kind, EquivalenceMiterKind::BitBlasted);
    // Zero solver conflicts would make the proof producer inconclusive. Building
    // still succeeds, demonstrating this API stops before SAT/DRAT.

    let mut producer = Prover::new();
    let a = producer.executor.create_input_bits("a", 8);
    let b = producer.executor.create_input_bits("b", 8);
    let result = producer.prove_equivalence_with_artifact(
        &function,
        vec![SymVal::Bits(a), SymVal::Bits(b)],
        SymMemory::new(),
        |_aig, args, _memory| Ok(args[0].clone()),
    );
    let EquivalenceProofResult::Proved(artifact) = result else {
        panic!("expected retained proof: {result:?}");
    };
    assert_eq!(expected.dimacs, artifact.dimacs);
    assert_eq!(expected.miter_kind, artifact.miter_kind);
    verify_equivalence_artifact(&function, &expected.dimacs, expected.miter_kind, &artifact)
        .unwrap();

    let mut fresh = Prover::new();
    let a = fresh.executor.create_input_bits("a", 8);
    let b = fresh.executor.create_input_bits("b", 8);
    let again = fresh.build_expected_equivalence_obligation(
        &function,
        vec![SymVal::Bits(a), SymVal::Bits(b)],
        SymMemory::new(),
        |_aig, args, _memory| Ok(args[0].clone()),
    );
    assert_eq!(again, ExpectedObligationResult::Built(expected));
}

#[test]
fn solver_free_builder_refuses_before_callback_on_invalid_or_incomplete_input() {
    let mut function = xor_cancel();
    function.blocks[0].terminator = WirTerminator::Unreachable;
    let mut called = false;
    let mut prover = Prover::new();
    let a = prover.executor.create_input_bits("a", 8);
    let b = prover.executor.create_input_bits("b", 8);
    let result = prover.build_expected_equivalence_obligation(
        &function,
        vec![SymVal::Bits(a), SymVal::Bits(b)],
        SymMemory::new(),
        |_aig, _args, _memory| {
            called = true;
            Ok(SymVal::constant_bits(8, 0))
        },
    );
    assert!(matches!(result, ExpectedObligationResult::Unknown(_)));
    assert!(
        !called,
        "unreachable path must be rejected before model callback"
    );

    function.blocks[0].terminator = WirTerminator::Trap("bad path".into());
    let mut called = false;
    let mut prover = Prover::new();
    let a = prover.executor.create_input_bits("a", 8);
    let b = prover.executor.create_input_bits("b", 8);
    let result = prover.build_expected_equivalence_obligation(
        &function,
        vec![SymVal::Bits(a), SymVal::Bits(b)],
        SymMemory::new(),
        |_aig, _args, _memory| {
            called = true;
            Ok(SymVal::constant_bits(8, 0))
        },
    );
    assert!(matches!(result, ExpectedObligationResult::Unknown(_)));
    assert!(
        !called,
        "reachable trap must be rejected before model callback"
    );

    let function = xor_cancel();
    let mut prover = Prover::new();
    let a = prover.executor.create_input_bits("a", 8);
    let b = prover.executor.create_input_bits("b", 8);
    let mut called = false;
    let result = prover.build_expected_equivalence_obligation(
        &function,
        vec![
            SymVal::Bits(a),
            SymVal::Bits(b),
            SymVal::constant_bits(8, 1),
        ],
        SymMemory::new(),
        |_aig, _args, _memory| {
            called = true;
            Ok(SymVal::constant_bits(8, 0))
        },
    );
    assert!(matches!(result, ExpectedObligationResult::Unknown(_)));
    assert!(
        !called,
        "argument arity must be checked before model callback"
    );
}

#[test]
fn disconnected_blocks_require_global_edge_wellformedness_but_ignore_dead_behavior() {
    let mut malformed = xor_cancel();
    malformed.blocks.push(BasicBlock {
        id: BlockId(7),
        instructions: vec![],
        terminator: WirTerminator::Jump(BlockId(8)),
    });

    let mut prover = Prover::new();
    let a = prover.executor.create_input_bits("a", 8);
    let b = prover.executor.create_input_bits("b", 8);
    let mut callback_called = false;
    let result = prover.build_expected_equivalence_obligation(
        &malformed,
        vec![SymVal::Bits(a), SymVal::Bits(b)],
        SymMemory::new(),
        |_aig, _args, _memory| {
            callback_called = true;
            Ok(SymVal::constant_bits(8, 0))
        },
    );
    let ExpectedObligationResult::Unknown(reason) = result else {
        panic!("disconnected missing target must be refused: {result:?}");
    };
    assert!(reason.contains("missing block id 8"), "{reason}");
    assert!(
        !callback_called,
        "global structural errors must be rejected before the model callback"
    );

    let mut prover = Prover::new();
    let a = prover.executor.create_input_bits("a", 8);
    let b = prover.executor.create_input_bits("b", 8);
    let mut callback_called = false;
    let result = prover.prove_equivalence_with_artifact(
        &malformed,
        vec![SymVal::Bits(a), SymVal::Bits(b)],
        SymMemory::new(),
        |_aig, _args, _memory| {
            callback_called = true;
            Ok(SymVal::constant_bits(8, 0))
        },
    );
    assert!(matches!(result, EquivalenceProofResult::Unknown(_)));
    assert!(
        !callback_called,
        "artifact production must share the global structural guard"
    );

    let mut well_formed_dead_block = xor_cancel();
    well_formed_dead_block.blocks.push(BasicBlock {
        id: BlockId(7),
        instructions: vec![],
        terminator: WirTerminator::Unreachable,
    });
    let mut prover = Prover::new();
    let a = prover.executor.create_input_bits("a", 8);
    let b = prover.executor.create_input_bits("b", 8);
    let result = prover.build_expected_equivalence_obligation(
        &well_formed_dead_block,
        vec![SymVal::Bits(a), SymVal::Bits(b)],
        SymMemory::new(),
        |_aig, args, _memory| Ok(args[0].clone()),
    );
    assert!(
        matches!(result, ExpectedObligationResult::Built(_)),
        "a structurally valid disconnected Unreachable block must be ignored: {result:?}"
    );
}

#[test]
fn solver_free_builder_refuses_bounded_loop_execution() {
    let function = Function {
        name: "bounded_loop_obligation".into(),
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
        unroll_bound: 1,
        ..coding_adventures_warrant_ir::SymbolicConfig::default()
    });
    let input = SymVal::Bool(prover.executor.create_input_bool("loop"));
    let result = prover.build_expected_equivalence_obligation(
        &function,
        vec![input],
        SymMemory::new(),
        |_aig, _args, _memory| Ok(SymVal::constant_bits(8, 0)),
    );
    assert!(matches!(result, ExpectedObligationResult::Unknown(_)));
}

#[test]
fn solver_free_builder_rejects_type_and_specification_width_drift() {
    let function = xor_cancel();
    let mut prover = Prover::new();
    let a = prover.executor.create_input_bits("a", 8);
    let result = prover.build_expected_equivalence_obligation(
        &function,
        vec![SymVal::Bits(a), SymVal::constant_bits(16, 0)],
        SymMemory::new(),
        |_aig, _args, _memory| Ok(SymVal::constant_bits(8, 0)),
    );
    assert!(matches!(result, ExpectedObligationResult::Unknown(_)));

    let make = |constant| {
        let mut prover = Prover::new();
        let a = prover.executor.create_input_bits("a", 8);
        let b = prover.executor.create_input_bits("b", 8);
        prover.build_expected_equivalence_obligation(
            &function,
            vec![SymVal::Bits(a), SymVal::Bits(b)],
            SymMemory::new(),
            |_aig, _args, _memory| Ok(SymVal::constant_bits(8, constant)),
        )
    };
    let ExpectedObligationResult::Built(zero) = make(0) else {
        panic!("expected first obligation");
    };
    let ExpectedObligationResult::Built(one) = make(1) else {
        panic!("expected second obligation");
    };
    assert_ne!(
        zero.dimacs, one.dimacs,
        "model drift must alter the obligation"
    );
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
fn cfg_limit_is_checked_before_spec_builder_for_both_apis() {
    const CFG_LIMIT: usize = 4_096;
    let make_cfg = |block_count| Function {
        name: "cfg_limit_artifact".into(),
        params: vec![],
        return_type: WirType::Bool,
        blocks: (0..block_count)
            .map(|id| BasicBlock {
                id: BlockId(id),
                instructions: vec![],
                terminator: WirTerminator::Return(Some(WirExpr::ConstBool(true))),
            })
            .collect(),
        ranking_metric: None,
    };
    let function = make_cfg(CFG_LIMIT + 1);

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

    let mut expected_prover = Prover::new();
    let mut expected_callback_called = false;
    let expected = expected_prover.build_expected_equivalence_obligation(
        &function,
        vec![],
        SymMemory::new(),
        |_aig, _args, _memory| {
            expected_callback_called = true;
            Ok(SymVal::constant_bool(true))
        },
    );
    assert!(
        matches!(expected, ExpectedObligationResult::Unknown(_)),
        "got {expected:?}"
    );
    assert!(!expected_callback_called);

    let mut at_limit_prover = Prover::new();
    let mut at_limit_callback_called = false;
    let at_limit = at_limit_prover.build_expected_equivalence_obligation(
        &make_cfg(CFG_LIMIT),
        vec![],
        SymMemory::new(),
        |_aig, _args, _memory| {
            at_limit_callback_called = true;
            Ok(SymVal::constant_bool(true))
        },
    );
    assert!(
        matches!(at_limit, ExpectedObligationResult::Built(_)),
        "the exact 4,096-block limit should be admitted: {at_limit:?}"
    );
    assert!(at_limit_callback_called);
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
