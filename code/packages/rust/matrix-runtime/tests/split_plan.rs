use compute_ir::{ExecutorId, PlacedOp};
use matrix_ir::{DType, Graph, GraphBuilder, Shape};
use matrix_runtime::{BackendProfile, Runtime, SplitPlanError, CPU_EXECUTOR};
use std::collections::HashMap;

const GPU: ExecutorId = ExecutorId(1);

fn profile(kind: &str, throughput: u32, launch: u32, bandwidth: u32) -> BackendProfile {
    BackendProfile {
        kind: kind.into(),
        supported_ops: u32::MAX,
        supported_dtypes: 1 << DType::F32.wire_tag(),
        gflops_f32: throughput,
        gflops_f64: 0,
        gflops_u8: 0,
        gflops_i32: 0,
        host_to_device_bw: bandwidth,
        device_to_host_bw: bandwidth,
        device_internal_bw: bandwidth,
        launch_overhead_ns: launch,
        transport_latency_ns: 0,
        on_device_mib: 0,
        max_tensor_rank: 4,
        max_dim: 65_535,
    }
}

fn runtime(launch: u32, bandwidth: u32) -> Runtime {
    let mut rt = Runtime::new(profile("cpu", 40, 0, bandwidth));
    assert_eq!(
        rt.register("gpu", profile("gpu", 5000, launch, bandwidth)),
        GPU
    );
    rt
}

fn fork_join() -> Graph {
    let mut g = GraphBuilder::new();
    let shape = Shape::from(&[64, 64]);
    let x = g.input(DType::F32, shape.clone());
    let y = g.input(DType::F32, shape.clone());
    let independent = g.input(DType::F32, shape);
    let fork = g.neg(&x);
    let left = g.matmul(&fork, &y);
    let side = g.neg(&independent);
    let right = g.matmul(&fork, &fork);
    let join = g.add(&left, &right);
    for value in [&join, &side, &left, &x] {
        g.output(value);
    }
    g.build().unwrap()
}

#[test]
fn noncontiguous_split_keeps_exact_ordinary_plan_on_tie() {
    let rt = runtime(700, 20);
    let graph = fork_join();
    let ordinary = rt.plan(&graph).unwrap();
    let selected = rt.plan_split(&graph, GPU, &HashMap::new()).unwrap();
    assert_eq!(selected.plan(), &ordinary);
    assert!(selected.uses_ordinary_plan());
    assert_eq!(selected.score(), &ordinary.placement_score().unwrap());
    assert_eq!(selected.score().serial_estimated_ns, Some(4_150));
    assert_eq!(selected.score().transfers.count, 2);
    assert_eq!(selected.score().transfers.bytes, 32_768);
    let executors: Vec<_> = selected
        .plan()
        .ops
        .iter()
        .filter_map(|event| match event {
            PlacedOp::Compute { executor, .. } => Some(*executor),
            _ => None,
        })
        .collect();
    assert_eq!(executors, [CPU_EXECUTOR, GPU, CPU_EXECUTOR, GPU, GPU]);
    let outputs: Vec<_> = selected
        .plan()
        .outputs
        .iter()
        .map(|out| (out.id, out.residency.executor))
        .collect();
    assert_eq!(
        outputs,
        graph
            .outputs
            .iter()
            .copied()
            .zip([GPU, CPU_EXECUTOR, GPU, CPU_EXECUTOR])
            .collect::<Vec<_>>()
    );
}

#[test]
fn inclusive_caps_and_refusal_apply_to_emitted_buffers() {
    let rt = runtime(700, 20);
    let mut g = GraphBuilder::new();
    let x = g.input(DType::F32, Shape::from(&[64, 64]));
    let y = g.input(DType::F32, Shape::from(&[64, 64]));
    let out = g.matmul(&x, &y);
    g.output(&out);
    let graph = g.build().unwrap();
    let admitted = rt
        .plan_split(&graph, GPU, &HashMap::from([(GPU, 49_152)]))
        .unwrap();
    assert_eq!(admitted.plan().outputs[0].residency.executor, GPU);
    assert_eq!(admitted.score().executors[&GPU].peak_live_bytes, 49_152);
    let cpu = rt
        .plan_split(&graph, GPU, &HashMap::from([(GPU, 49_151)]))
        .unwrap();
    assert_eq!(cpu.plan().outputs[0].residency.executor, CPU_EXECUTOR);
    assert_eq!(cpu.score().executors[&CPU_EXECUTOR].peak_live_bytes, 49_152);
    assert!(!cpu.uses_ordinary_plan());

    assert!(matches!(
        rt.plan_split(
            &graph,
            GPU,
            &HashMap::from([(GPU, 49_151), (CPU_EXECUTOR, 49_151)])
        ),
        Err(SplitPlanError::NoPlacementFits {
            available_bytes: 49_151,
            required_peak_bytes: 49_152,
            ..
        })
    ));
}

#[test]
fn rejects_a_ninth_flexible_operator() {
    let rt = runtime(700, 20);
    let mut g = GraphBuilder::new();
    let mut x = g.input(DType::F32, Shape::from(&[2]));
    for _ in 0..9 {
        x = g.neg(&x);
    }
    g.output(&x);
    let graph = g.build().unwrap();
    assert!(matches!(
        rt.plan_split(&graph, GPU, &HashMap::new()),
        Err(SplitPlanError::TooManyChoices {
            actual: 9,
            maximum: 8
        })
    ));
}

#[test]
fn shape_eligibility_and_malformed_ingress_are_checked() {
    let graph = fork_join();
    let mut rt = runtime(700, 20);
    let mut tight = rt.executors()[1].profile.clone();
    tight.max_dim = 63;
    rt.update_profile(GPU, tight);
    let cpu = rt.plan_split(&graph, GPU, &HashMap::new()).unwrap();
    assert!(cpu.plan().ops.iter().all(|event| !matches!(
        event, PlacedOp::Compute { executor, .. } if *executor != CPU_EXECUTOR
    )));

    let mut invalid = graph;
    invalid.inputs[0].shape = Shape::from(&[1]);
    assert!(matches!(
        rt.plan_split(&invalid, GPU, &HashMap::new()),
        Err(SplitPlanError::InvalidInput { .. })
    ));
    rt.set_healthy(GPU, false);
    assert!(matches!(
        rt.plan_split(&fork_join(), GPU, &HashMap::new()),
        Err(SplitPlanError::UnavailableExecutor { executor: GPU })
    ));
}

#[test]
fn forwarded_outputs_and_zero_extent_keep_exact_identities() {
    let rt = runtime(700, 20);
    let mut g = GraphBuilder::new();
    let x = g.input(DType::F32, Shape::from(&[0]));
    g.output(&x);
    g.output(&x);
    let graph = g.build().unwrap();
    let result = rt
        .plan_split(&graph, GPU, &HashMap::from([(CPU_EXECUTOR, 0), (GPU, 0)]))
        .unwrap();
    assert!(result.uses_ordinary_plan());
    assert_eq!(
        result.plan().outputs,
        [
            result.plan().inputs[0].clone(),
            result.plan().inputs[0].clone()
        ]
    );
    assert_eq!(result.score().executors[&CPU_EXECUTOR].peak_live_bytes, 0);
    assert_eq!(result.score().serial_estimated_ns, None);
}

#[test]
fn refuses_outside_pair_caps_and_unsupported_workload() {
    let mut rt = runtime(700, 20);
    let third = rt.register("third", profile("third", 10, 0, 20));
    assert!(
        matches!(rt.plan_split(&fork_join(), GPU, &HashMap::from([(third, 0)])),
        Err(SplitPlanError::BudgetOutsidePair { executor }) if executor == third)
    );

    let mut g = GraphBuilder::new();
    let x = g.input(DType::F32, Shape::from(&[65_535, 65_535, 65_535, 65_535]));
    g.output(&x);
    assert!(
        matches!(rt.plan_split(&g.build().unwrap(), GPU, &HashMap::new()),
        Err(SplitPlanError::UnsupportedTensor { tensor }) if tensor == x.id)
    );

    let mut g = GraphBuilder::new();
    let x = g.input(DType::F32, Shape::from(&[1]));
    let y = g.abs(&x);
    g.output(&y);
    assert!(matches!(
        rt.plan_split(&g.build().unwrap(), GPU, &HashMap::new()),
        Err(SplitPlanError::UnsupportedOperation { op_index: 0 })
    ));
}

#[test]
fn refuses_compute_output_reuse_before_considering_placements() {
    let rt = runtime(700, 20);
    for reused_input in [false, true] {
        let mut builder = GraphBuilder::new();
        let input = builder.input(DType::F32, Shape::from(&[2]));
        let first = builder.neg(&input);
        let second = builder.neg(&input);
        let reused = if reused_input { &input } else { &first };
        builder.output(reused);
        let mut graph = builder.build().unwrap();
        graph.ops[1] = matrix_ir::Op::Neg {
            input: input.id,
            output: reused.id,
        };
        assert!(graph.validate().is_ok());
        assert!(matches!(
            rt.plan_split(&graph, GPU, &HashMap::new()),
            Err(SplitPlanError::NonCanonicalOutput { op_index: 1, expected, actual })
                if expected == second.id && actual == reused.id
        ));
    }
}

#[test]
fn checks_input_id_block_without_reordering_host_ingress() {
    let rt = runtime(700, 20);
    let mut graph = fork_join();
    graph.inputs.swap(0, 2);
    let result = rt.plan_split(&graph, GPU, &HashMap::new()).unwrap();
    assert_eq!(
        result
            .plan()
            .inputs
            .iter()
            .map(|input| input.id)
            .collect::<Vec<_>>(),
        graph
            .inputs
            .iter()
            .map(|input| input.id)
            .collect::<Vec<_>>()
    );

    let mut builder = GraphBuilder::new();
    builder.input(DType::F32, Shape::from(&[2]));
    let forwarded = builder.input(DType::F32, Shape::from(&[2]));
    builder.output(&forwarded);
    let mut hole = builder.build().unwrap();
    hole.inputs.remove(0);
    assert!(hole.validate().is_ok());
    assert!(matches!(
        rt.plan_split(&hole, GPU, &HashMap::new()),
        Err(SplitPlanError::InvalidInput { tensor }) if tensor == forwarded.id
    ));
}

#[test]
fn native_byte_ceiling_is_checked_at_one_word_resolution() {
    let mut cpu = profile("cpu", 40, 0, 20);
    cpu.max_dim = u32::MAX;
    let mut gpu = profile("gpu", 5000, 700, 20);
    gpu.max_dim = u32::MAX;
    let mut rt = Runtime::new(cpu);
    assert_eq!(rt.register("gpu", gpu), GPU);
    for words in [4_194_304, 4_194_305] {
        let mut builder = GraphBuilder::new();
        let input = builder.input(DType::F32, Shape::from(&[1, words]));
        let output = builder.neg(&input);
        builder.output(&output);
        let graph = builder.build().unwrap();
        let result = rt.plan_split(&graph, GPU, &HashMap::new());
        if words == 4_194_304 {
            let selected = result.unwrap();
            let output = &selected.plan().outputs[0];
            assert_eq!(output.shape.byte_size(output.dtype), Some(16_777_216));
        } else {
            assert!(
                matches!(result, Err(SplitPlanError::UnsupportedTensor { tensor }) if tensor == input.id)
            );
        }
    }
}
