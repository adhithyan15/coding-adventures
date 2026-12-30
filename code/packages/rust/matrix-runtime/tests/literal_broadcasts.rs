use compute_ir::{PlacedOp, CPU_EXECUTOR};
use matrix_ir::{Constant, DType, Graph, GraphBuilder, Op, Shape, TensorId};
use matrix_runtime::{
    materialize_literal_broadcasts, BackendProfile, LiteralBroadcastBudget, LiteralBroadcastError,
    Runtime,
};

const BROADCAST: u32 = 1 << 0x13;
const MATMUL: u32 = 1 << 0x15;
const CONST: u32 = 1 << 0x1B;

fn profile(ops: u32) -> BackendProfile {
    BackendProfile {
        kind: "test-target".into(),
        supported_ops: ops,
        supported_dtypes: 0b0010_0111,
        gflops_f32: 5000,
        gflops_f64: 5000,
        gflops_u8: 5000,
        gflops_i32: 5000,
        host_to_device_bw: 20,
        device_to_host_bw: 20,
        device_internal_bw: 100,
        launch_overhead_ns: 0,
        transport_latency_ns: 0,
        on_device_mib: 1024,
        max_tensor_rank: 4,
        max_dim: 65535,
    }
}

fn little_endian(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn static_broadcast(source: &[u32], target: &[u32], words: &[u32]) -> Graph {
    let mut g = GraphBuilder::new();
    let input = g.constant(DType::F32, Shape::from(source), little_endian(words));
    let b = g.broadcast(&input, Shape::from(target));
    g.output(&b);
    g.build().unwrap()
}

fn expect_folded_bytes(graph: &Graph, op: usize, words: &[u32]) {
    let Op::Const { constant, output } = graph.ops[op] else {
        panic!("missing folded Const")
    };
    let c = &graph.constants[constant as usize];
    assert_eq!(c.bytes, little_endian(words));
    assert_eq!(&c.tensor.shape, &graph.tensor(output).unwrap().shape);
}

#[test]
fn row_major_materialization_preserves_signed_zero_and_frozen_bindings() {
    let mut graph = static_broadcast(&[2, 1], &[2, 3], &[0x8000_0000, 0]);
    let initial = graph.clone();
    let budget = LiteralBroadcastBudget {
        added_bytes: 24,
        index_steps: 12,
    };
    let report = materialize_literal_broadcasts(&mut graph, &profile(CONST), budget).unwrap();
    assert_eq!(
        (report.folded, report.added_bytes, report.index_steps),
        (1, 24, 12)
    );
    assert_eq!(graph.inputs, initial.inputs);
    assert_eq!(graph.outputs, initial.outputs);
    assert_eq!(&graph.tensors[..initial.tensors.len()], initial.tensors);
    assert_eq!(
        &graph.constants[..initial.constants.len()],
        initial.constants
    );
    assert_eq!(graph.ops[0], initial.ops[0]);
    expect_folded_bytes(
        &graph,
        1,
        &[0x8000_0000; 3]
            .into_iter()
            .chain([0; 3])
            .collect::<Vec<_>>(),
    );
    assert_eq!(graph.ops[1].output(), initial.ops[1].output());
    graph.validate().unwrap();
    let second = materialize_literal_broadcasts(
        &mut graph,
        &profile(CONST),
        LiteralBroadcastBudget::default(),
    )
    .unwrap();
    assert_eq!(second.folded, 0);
}

#[test]
fn static_direct_literal_scalar_and_inner_axis_preserve_payload_bits() {
    let mut scalar = static_broadcast(&[], &[], &[0x7fc1_2345]);
    let literal = scalar.constants[0].tensor.id;
    let Op::Broadcast { input, .. } = &mut scalar.ops[1] else {
        panic!("fixture changed")
    };
    *input = literal;
    scalar.ops.remove(0);
    materialize_literal_broadcasts(
        &mut scalar,
        &profile(CONST),
        LiteralBroadcastBudget::default(),
    )
    .unwrap();
    expect_folded_bytes(&scalar, 0, &[0x7fc1_2345]);
    let mut graph = static_broadcast(&[1, 2, 1], &[2, 2, 3], &[0x7fc0_1001, 0xffff_0032]);
    materialize_literal_broadcasts(
        &mut graph,
        &profile(CONST),
        LiteralBroadcastBudget::default(),
    )
    .unwrap();
    expect_folded_bytes(
        &graph,
        1,
        &[0x7fc0_1001; 3]
            .into_iter()
            .chain([0xffff_0032; 3])
            .cycle()
            .take(12)
            .collect::<Vec<_>>(),
    );
}

#[test]
fn no_edits_for_dynamic_data_unsupported_targets_or_a_native_broadcast() {
    let same = static_broadcast(&[1, 2], &[2, 2], &[1, 2]);
    let mut no_fold = profile(CONST);
    no_fold.max_dim = 1;
    let mut missing_dtype = profile(CONST);
    missing_dtype.supported_dtypes = 2;
    for p in [
        profile(0),
        profile(CONST | BROADCAST),
        no_fold,
        missing_dtype,
    ] {
        let mut graph = same.clone();
        let report =
            materialize_literal_broadcasts(&mut graph, &p, LiteralBroadcastBudget::default())
                .unwrap();
        assert_eq!(report.folded, 0);
        assert_eq!(graph, same);
    }
    let mut b = GraphBuilder::new();
    let input = b.input(DType::F32, Shape::from(&[1, 2]));
    let dynamic = b.broadcast(&input, Shape::from(&[2, 2]));
    b.output(&dynamic);
    let mut graph = b.build().unwrap();
    let original = graph.clone();
    let report = materialize_literal_broadcasts(
        &mut graph,
        &profile(CONST),
        LiteralBroadcastBudget::default(),
    )
    .unwrap();
    assert_eq!(report.folded, 0);
    assert_eq!(graph, original);
}

#[test]
fn budget_is_checked_before_any_replacement() {
    let mut b = GraphBuilder::new();
    let source = b.constant(
        DType::F32,
        Shape::from(&[1, 2]),
        little_endian(&[0x8000_0000, 0]),
    );
    let first = b.broadcast(&source, Shape::from(&[2, 2]));
    let second = b.broadcast(&source, Shape::from(&[3, 2]));
    b.output(&first);
    b.output(&second);
    let base = b.build().unwrap();
    for budget in [
        LiteralBroadcastBudget {
            added_bytes: 39,
            index_steps: 20,
        },
        LiteralBroadcastBudget {
            added_bytes: 40,
            index_steps: 19,
        },
    ] {
        let mut graph = base.clone();
        let rejected = materialize_literal_broadcasts(&mut graph, &profile(CONST), budget);
        assert!(matches!(
            rejected,
            Err(LiteralBroadcastError::BudgetExceeded)
        ));
        assert_eq!(graph, base);
    }
    let mut graph = base;
    let report = materialize_literal_broadcasts(
        &mut graph,
        &profile(CONST),
        LiteralBroadcastBudget {
            added_bytes: 40,
            index_steps: 20,
        },
    )
    .unwrap();
    assert_eq!(
        (report.folded, report.added_bytes, report.index_steps),
        (2, 40, 20)
    );
}

#[test]
fn tensor_provenance_must_be_unambiguous_and_in_range() {
    let mut g = GraphBuilder::new();
    let user = g.input(DType::F32, Shape::from(&[1, 1]));
    let c = g.constant(DType::F32, Shape::from(&[1, 1]), little_endian(&[7]));
    let y = g.broadcast(&c, Shape::from(&[2, 3]));
    g.output(&y);
    let original = g.build().unwrap();
    let mut conflicting = original.clone();
    conflicting.ops.insert(
        1,
        Op::Neg {
            input: user.id,
            output: c.id,
        },
    );
    // Current MatrixIR validation accepts the duplicate producer, so
    // target preparation has to guard this static-provenance assumption.
    conflicting.validate().unwrap();
    let before = conflicting.clone();
    assert!(matches!(
        materialize_literal_broadcasts(&mut conflicting, &profile(CONST), LiteralBroadcastBudget::default()),
        Err(LiteralBroadcastError::AmbiguousTensor(id)) if id==c.id
    ));
    assert_eq!(conflicting, before);

    let mut out_of_range = original.clone();
    out_of_range.constants[0].tensor.id = TensorId(u32::MAX);
    let before = out_of_range.clone();
    assert!(materialize_literal_broadcasts(
        &mut out_of_range,
        &profile(CONST),
        LiteralBroadcastBudget::default()
    )
    .is_err());
    assert_eq!(out_of_range, before);

    let mut inconsistent = original;
    let Constant { tensor, .. } = &mut inconsistent.constants[0];
    tensor.shape = Shape::from(&[1, 2]);
    let before = inconsistent.clone();
    assert!(materialize_literal_broadcasts(
        &mut inconsistent,
        &profile(CONST),
        LiteralBroadcastBudget::default()
    )
    .is_err());
    assert_eq!(inconsistent, before);
}

#[test]
fn preparation_unlocks_a_const_matmul_target_without_changing_default_planning() {
    let mut b = GraphBuilder::new();
    let a = b.input(DType::F32, Shape::from(&[4, 2]));
    let frozen = b.constant(
        DType::F32,
        Shape::from(&[1, 2]),
        little_endian(&[0x3f80_0000; 2]),
    );
    let wide = b.broadcast(&frozen, Shape::from(&[2, 2]));
    let out = b.matmul(&a, &wide);
    b.output(&out);
    let mut graph = b.build().unwrap();
    let target = profile(CONST | MATMUL);
    let mut runtime = Runtime::new(profile(u32::MAX));
    let gpu = runtime.register("test-target", target.clone());
    let original = runtime.plan(&graph).unwrap();
    assert!(original.ops.iter().any(|op| matches!(op,PlacedOp::Compute {
        op: Op::Broadcast { .. }, executor, ..
    } if *executor==CPU_EXECUTOR)));
    runtime.set_healthy(CPU_EXECUTOR, false);
    assert!(runtime.plan(&graph).is_err());
    let report =
        materialize_literal_broadcasts(&mut graph, &target, LiteralBroadcastBudget::default())
            .unwrap();
    assert_eq!(report.folded, 1);
    let placed = runtime.plan(&graph).unwrap();
    placed.validate().unwrap();
    assert!(placed
        .ops
        .iter()
        .filter_map(|op| match op {
            PlacedOp::Compute { executor, .. } => Some(*executor),
            _ => None,
        })
        .all(|executor| executor == gpu));
}

#[test]
fn hard_byte_work_and_literal_limits_are_inclusive() {
    let fixture = |width| {
        let mut b = GraphBuilder::new();
        let scalar = b.constant(
            DType::F64,
            Shape::from(&[1, 1]),
            (-0.0_f64).to_bits().to_le_bytes().to_vec(),
        );
        let output = b.broadcast(&scalar, Shape::from(&[1024, width]));
        b.output(&output);
        b.build().unwrap()
    };
    let unlimited = LiteralBroadcastBudget {
        added_bytes: u64::MAX,
        index_steps: u64::MAX,
    };
    let mut exact = fixture(1024);
    let report = materialize_literal_broadcasts(&mut exact, &profile(CONST), unlimited).unwrap();
    assert_eq!(
        (report.added_bytes, report.index_steps),
        (8 * 1024 * 1024, 2 * 1024 * 1024)
    );
    let bytes = &exact.constants.last().unwrap().bytes;
    assert_eq!(&bytes[..8], &(-0.0_f64).to_bits().to_le_bytes());
    assert_eq!(
        &bytes[bytes.len() - 8..],
        &(-0.0_f64).to_bits().to_le_bytes()
    );
    let mut above = fixture(1025);
    let before = above.clone();
    assert!(matches!(
        materialize_literal_broadcasts(&mut above, &profile(CONST), unlimited),
        Err(LiteralBroadcastError::BudgetExceeded)
    ));
    assert_eq!(above, before);

    let many = |count| {
        let mut b = GraphBuilder::new();
        let lit = b.constant(DType::U8, Shape::from(&[1]), vec![253]);
        for _ in 0..count {
            let result = b.broadcast(&lit, Shape::from(&[2]));
            b.output(&result);
        }
        b.build().unwrap()
    };
    let mut allowed = many(1024);
    assert_eq!(
        materialize_literal_broadcasts(&mut allowed, &profile(CONST), unlimited)
            .unwrap()
            .folded,
        1024
    );
    let mut rejected = many(1025);
    let before = rejected.clone();
    assert!(matches!(
        materialize_literal_broadcasts(&mut rejected, &profile(CONST), unlimited),
        Err(LiteralBroadcastError::BudgetExceeded)
    ));
    assert_eq!(rejected, before);
}

#[test]
fn exact_word_projection_matches_independent_reverse_indexing() {
    let mut random = 20853_u32;
    let mut draw = || {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        random
    };
    for i in 0..96 {
        let rank = i % 5;
        let target: Vec<_> = (0..rank).map(|_| 1 + draw() % 4).collect();
        let source: Vec<_> = target
            .iter()
            .map(|&d| if draw() % 2 == 0 { 1 } else { d })
            .collect();
        let words: Vec<_> = (0..source.iter().product::<u32>())
            .map(|_| draw())
            .collect();
        let mut graph = static_broadcast(&source, &target, &words);
        let mut expected = Vec::new();
        for mut position in 0..target.iter().product::<u32>() {
            let mut stride = 1;
            let mut at = 0;
            for (&target_d, &source_d) in target.iter().zip(&source).rev() {
                if source_d > 1 {
                    at += (position % target_d) * stride;
                }
                position /= target_d;
                stride *= source_d;
            }
            expected.push(words[at as usize]);
        }
        let report = materialize_literal_broadcasts(
            &mut graph,
            &profile(CONST),
            LiteralBroadcastBudget::default(),
        )
        .unwrap();
        assert_eq!(report.folded, 1);
        expect_folded_bytes(&graph, 1, &expected);
    }
}
