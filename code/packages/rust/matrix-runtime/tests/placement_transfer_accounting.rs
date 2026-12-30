use compute_ir::{ComputeGraph, ExecutorId, PlacedOp, CPU_EXECUTOR};
use matrix_ir::{DType, Graph, GraphBuilder, Shape, TensorId};
use matrix_runtime::{BackendProfile, Runtime};

fn profile(kind: &str, f32_rate: u32) -> BackendProfile {
    BackendProfile {
        kind: kind.into(),
        supported_ops: u32::MAX,
        supported_dtypes: u8::MAX,
        gflops_f32: f32_rate,
        gflops_f64: 1,
        gflops_u8: 1,
        gflops_i32: 1,
        host_to_device_bw: 64,
        device_to_host_bw: 64,
        device_internal_bw: 64,
        launch_overhead_ns: 0,
        transport_latency_ns: 0,
        on_device_mib: 256,
        max_tensor_rank: 4,
        max_dim: 1024,
    }
}

fn supports(gpu: &mut BackendProfile, graph: &Graph, op_indexes: &[usize]) {
    gpu.supported_ops = op_indexes
        .iter()
        .fold(0, |mask, &index| mask | 1 << graph.ops[index].wire_tag());
}

fn compute_executors(placed: &ComputeGraph) -> Vec<ExecutorId> {
    placed
        .ops
        .iter()
        .filter_map(|op| match op {
            PlacedOp::Compute { executor, .. } => Some(*executor),
            _ => None,
        })
        .collect()
}

fn transitions(placed: &ComputeGraph) -> Vec<(TensorId, ExecutorId, ExecutorId, u64, u64)> {
    placed
        .ops
        .iter()
        .filter_map(|op| match op {
            PlacedOp::Transfer {
                tensor,
                src,
                dst,
                bytes,
                timing,
            } => Some((
                *tensor,
                src.executor,
                dst.executor,
                *bytes,
                timing.estimated_ns,
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn one_move_is_charged_for_a_repeated_operand_in_greedy_placement() {
    let mut graph = GraphBuilder::new();
    let input = graph.input(DType::F32, Shape::from(&[128]));
    let doubled = graph.add(&input, &input);
    let returned = graph.cast(&doubled, DType::I32);
    graph.output(&returned);
    let graph = graph.build().unwrap();

    let mut runtime = Runtime::new(profile("cpu", 1));
    let mut gpu = profile("fake-gpu", 32);
    gpu.host_to_device_bw = 8;
    gpu.device_to_host_bw = 256;
    supports(&mut gpu, &graph, &[0]);
    let gpu = runtime.register("fake-gpu", gpu);

    let placed = runtime.plan(&graph).unwrap();
    placed.validate().unwrap();
    assert_eq!(compute_executors(&placed), [gpu, CPU_EXECUTOR]);
    assert_eq!(
        transitions(&placed),
        [
            (input.id, CPU_EXECUTOR, gpu, 512, 64),
            (doubled.id, gpu, CPU_EXECUTOR, 512, 2),
        ]
    );
}

#[test]
fn a_later_consumer_scores_the_input_at_its_last_destination() {
    let mut graph = GraphBuilder::new();
    let input = graph.input(DType::F32, Shape::from(&[128]));
    let expensive = graph.exp(&input);
    let cheap = graph.neg(&input);
    let returned = graph.cast(&cheap, DType::I32);
    graph.output(&expensive);
    graph.output(&returned);
    let graph = graph.build().unwrap();

    let mut runtime = Runtime::new(profile("cpu", 4));
    let mut gpu = profile("fake-gpu", 32);
    gpu.host_to_device_bw = 8;
    gpu.device_to_host_bw = 512;
    supports(&mut gpu, &graph, &[0, 1]);
    let gpu = runtime.register("fake-gpu", gpu);

    let placed = runtime.plan(&graph).unwrap();
    placed.validate().unwrap();
    assert_eq!(compute_executors(&placed), [gpu, gpu, CPU_EXECUTOR]);
    assert_eq!(
        transitions(&placed),
        [
            (input.id, CPU_EXECUTOR, gpu, 512, 64),
            (cheap.id, gpu, CPU_EXECUTOR, 512, 1),
        ]
    );
    assert_eq!(placed.outputs[0].residency.executor, gpu);
}

#[test]
fn emitted_transfer_timing_uses_the_actual_host_legs_and_keeps_gpu_outputs() {
    let mut graph = GraphBuilder::new();
    let input = graph.input(DType::F32, Shape::from(&[128]));
    let expensive = graph.exp(&input);
    let negated = graph.neg(&expensive);
    let returned = graph.cast(&negated, DType::I32);
    graph.output(&expensive);
    graph.output(&returned);
    let graph = graph.build().unwrap();

    let mut runtime = Runtime::new(profile("cpu", 1));
    let mut first = profile("first-gpu", 100);
    first.host_to_device_bw = 32;
    first.device_to_host_bw = 4;
    first.transport_latency_ns = 3;
    supports(&mut first, &graph, &[0]);
    let first = runtime.register("first-gpu", first);
    let mut second = profile("second-gpu", 100);
    second.host_to_device_bw = 16;
    second.device_to_host_bw = 2;
    second.transport_latency_ns = 13;
    supports(&mut second, &graph, &[1]);
    let second = runtime.register("second-gpu", second);

    let placed = runtime.plan(&graph).unwrap();
    placed.validate().unwrap();
    assert_eq!(compute_executors(&placed), [first, second, CPU_EXECUTOR]);
    assert_eq!(
        transitions(&placed),
        [
            (input.id, CPU_EXECUTOR, first, 512, 19),
            (expensive.id, first, second, 512, 176),
            (negated.id, second, CPU_EXECUTOR, 512, 269),
        ]
    );
    assert_eq!(placed.outputs[0].residency.executor, second);
}

#[test]
fn revisiting_a_device_still_migrates_from_the_current_residency() {
    let mut graph = GraphBuilder::new();
    let input = graph.input(DType::F32, Shape::from(&[128]));
    let exp = graph.exp(&input);
    let neg = graph.neg(&input);
    let tanh = graph.tanh(&input);
    for output in [&exp, &neg, &tanh, &input] {
        graph.output(output);
    }
    let graph = graph.build().unwrap();

    let mut runtime = Runtime::new(profile("cpu", 1));
    let mut first = profile("first-gpu", 100);
    first.transport_latency_ns = 3;
    supports(&mut first, &graph, &[0, 2]);
    let first = runtime.register("first-gpu", first);
    let mut second = profile("second-gpu", 100);
    second.transport_latency_ns = 5;
    supports(&mut second, &graph, &[1]);
    let second = runtime.register("second-gpu", second);

    let placed = runtime.plan(&graph).unwrap();
    placed.validate().unwrap();
    assert_eq!(compute_executors(&placed), [first, second, first]);
    assert_eq!(
        transitions(&placed),
        [
            (input.id, CPU_EXECUTOR, first, 512, 11),
            (input.id, first, second, 512, 24),
            (input.id, second, first, 512, 24),
        ]
    );
    assert_eq!(placed.outputs[3].residency.executor, first);
}

#[test]
fn a_uniform_device_candidate_pays_for_its_inline_literal_upload() {
    let mut graph = GraphBuilder::new();
    let input = graph.input(DType::F32, Shape::from(&[32]));
    graph.constant(DType::F32, Shape::from(&[64]), vec![0; 256]);
    let first = graph.neg(&input);
    let second = graph.neg(&first);
    let third = graph.neg(&second);
    graph.output(&third);
    let graph = graph.build().unwrap();

    let mut runtime = Runtime::new(profile("cpu", 1));
    let mut gpu = profile("fake-gpu", 32);
    gpu.host_to_device_bw = 2;
    gpu.launch_overhead_ns = 4;
    runtime.register("fake-gpu", gpu);

    let placed = runtime.plan(&graph).unwrap();
    placed.validate().unwrap();
    assert_eq!(placed.constants.len(), 1);
    assert_eq!(placed.constants[0].residency.executor, CPU_EXECUTOR);
    assert_eq!(compute_executors(&placed), [CPU_EXECUTOR; 4]);
    assert!(transitions(&placed).is_empty());
}

#[test]
fn uniform_cpu_can_beat_a_greedy_device_visit_with_slow_egress() {
    let mut graph = GraphBuilder::new();
    let input = graph.input(DType::F32, Shape::from(&[128]));
    let expensive = graph.exp(&input);
    let returned = graph.cast(&expensive, DType::I32);
    graph.output(&returned);
    let graph = graph.build().unwrap();

    let mut runtime = Runtime::new(profile("cpu", 4));
    let mut gpu = profile("fake-gpu", 128);
    gpu.device_to_host_bw = 1;
    supports(&mut gpu, &graph, &[0]);
    runtime.register("fake-gpu", gpu);

    let placed = runtime.plan(&graph).unwrap();
    placed.validate().unwrap();
    // The first compute alone costs 13 ns on the device against 160 ns
    // on CPU. Its required egress costs another 512 ns.
    assert_eq!(compute_executors(&placed), [CPU_EXECUTOR; 2]);
    assert!(transitions(&placed).is_empty());
}

fn direct_literal_chain(words: u32, unused_literal: bool, cpu_tail: bool) -> Graph {
    use matrix_ir::{Constant, Op, Tensor};

    let tensor = |id| Tensor::new(TensorId(id), DType::F32, Shape::from(&[words]));
    let input = tensor(0);
    let literal = tensor(1);
    let intermediate = tensor(2);
    let output = tensor(3);
    let mut table = vec![
        input.clone(),
        literal.clone(),
        intermediate.clone(),
        output.clone(),
    ];
    let mut constants = vec![Constant {
        tensor: literal.clone(),
        bytes: vec![0; words as usize * 4],
    }];
    let mut ops = vec![
        Op::Add {
            lhs: input.id,
            rhs: literal.id,
            output: intermediate.id,
        },
        Op::Add {
            lhs: intermediate.id,
            rhs: literal.id,
            output: output.id,
        },
    ];
    let mut returned = output.id;
    if unused_literal {
        let unused = tensor(table.len() as u32);
        constants.push(Constant {
            tensor: unused.clone(),
            bytes: vec![0; words as usize * 4],
        });
        table.push(unused);
    }
    if cpu_tail {
        let negated = tensor(table.len() as u32);
        ops.push(Op::Neg {
            input: returned,
            output: negated.id,
        });
        returned = negated.id;
        table.push(negated);
    }
    let graph = Graph {
        inputs: vec![input],
        outputs: vec![returned],
        ops,
        tensors: table,
        constants,
    };
    graph.validate().unwrap();
    graph
}

fn place_literal_chain(graph: &Graph, limit_mib: u32, ingress: u32) -> (ComputeGraph, ExecutorId) {
    let mut cpu = profile("cpu", 1);
    cpu.supported_ops &= !(1 << graph.ops[0].wire_tag());
    let mut planned = Runtime::new(cpu);
    let mut gpu_profile = profile("gpu", 32);
    gpu_profile.max_dim = u32::MAX;
    gpu_profile.on_device_mib = limit_mib;
    gpu_profile.host_to_device_bw = ingress;
    supports(&mut gpu_profile, graph, &[0, 1]);
    let gpu = planned.register("gpu", gpu_profile);
    let placed = planned.plan(graph).unwrap();
    placed.validate().unwrap();
    (placed, gpu)
}

#[test]
fn equally_priced_uniform_plan_uploads_used_literals_before_dispatch() {
    let graph = direct_literal_chain(128, false, false);
    let (placed, gpu) = place_literal_chain(&graph, 1, 8);
    assert_eq!(compute_executors(&placed), [gpu, gpu]);
    assert_eq!(placed.constants[0].residency.executor, gpu);
    assert_eq!(
        transitions(&placed),
        [(TensorId(0), CPU_EXECUTOR, gpu, 512, 64)]
    );

    let (ordinary, _) = place_literal_chain(&graph, 0, 8);
    let transfer_ns = |plan: &ComputeGraph| transitions(plan).iter().map(|r| r.4).sum::<u64>();
    assert_eq!(transfer_ns(&ordinary), transfer_ns(&placed) + 64);
    assert_eq!(ordinary.constants[0].residency.executor, CPU_EXECUTOR);
}

#[test]
fn equal_price_preserves_unavailable_ingress_and_unused_literal_placement() {
    for (unused, ingress) in [(true, 8), (false, 0)] {
        let graph = direct_literal_chain(128, unused, false);
        let (placed, gpu) = place_literal_chain(&graph, 1, ingress);
        assert_eq!(compute_executors(&placed), [gpu, gpu]);
        assert!(placed
            .constants
            .iter()
            .all(|literal| literal.residency.executor == CPU_EXECUTOR));
        assert_eq!(transitions(&placed).len(), 2);
    }
}

#[test]
fn literal_ingress_admits_exact_budget_and_respects_a_mixed_schedule() {
    let graph = direct_literal_chain(262_144, false, false);
    let (exact, gpu) = place_literal_chain(&graph, 4, 8);
    assert_eq!(exact.constants[0].residency.executor, gpu);

    let graph = direct_literal_chain(262_145, false, false);
    let (over, _) = place_literal_chain(&graph, 4, 8);
    assert_eq!(over.constants[0].residency.executor, CPU_EXECUTOR);

    let graph = direct_literal_chain(128, false, true);
    let (mixed, gpu) = place_literal_chain(&graph, 1, 8);
    assert_eq!(compute_executors(&mixed), [gpu, gpu, CPU_EXECUTOR]);
    assert_eq!(mixed.constants[0].residency.executor, CPU_EXECUTOR);
    assert_eq!(transitions(&mixed).len(), 3);
}
