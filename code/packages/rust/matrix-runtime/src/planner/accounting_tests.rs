use super::{plan, total_cost_for_placement, Registry};
use compute_ir::{ComputeGraph, ExecutorId, PlacedOp, CPU_EXECUTOR};
use executor_protocol::BackendProfile;
use matrix_ir::{DType, Graph, GraphBuilder, Op, Shape, TensorId};
use std::collections::HashMap;

struct Generator(u32);

impl Generator {
    fn below(&mut self, limit: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) % limit
    }
}

fn profile(kind: &str, rng: &mut Generator) -> BackendProfile {
    BackendProfile {
        kind: kind.into(),
        supported_ops: u32::MAX,
        supported_dtypes: u8::MAX,
        gflops_f32: 1 + rng.below(32),
        gflops_f64: 1,
        gflops_u8: 1,
        gflops_i32: 1,
        host_to_device_bw: rng.below(23),
        device_to_host_bw: rng.below(23),
        device_internal_bw: 1 + rng.below(64),
        launch_overhead_ns: rng.below(14),
        transport_latency_ns: rng.below(9),
        on_device_mib: 256,
        max_tensor_rank: 4,
        max_dim: 256,
    }
}

fn generated_graph(rng: &mut Generator) -> Graph {
    let mut builder = GraphBuilder::new();
    let width = 1 + rng.below(64);
    let shape = Shape::from(&[width]);
    let a = builder.input(DType::F32, shape.clone());
    let b = builder.input(DType::F32, shape.clone());
    let c = builder.constant(DType::F32, shape, vec![0; width as usize * 4]);
    let mut values = vec![a, b, c];
    for i in 0..(4 + rng.below(12)) {
        let lhs = &values[rng.below(values.len() as u32) as usize];
        let rhs = &values[rng.below(values.len() as u32) as usize];
        let out = match rng.below(6) {
            0 => builder.exp(lhs),
            1 => builder.neg(lhs),
            2 => builder.tanh(lhs),
            3 => builder.abs(lhs),
            4 => builder.add(lhs, if i % 2 == 0 { lhs } else { rhs }),
            _ => builder.mul(lhs, rhs),
        };
        values.push(out);
    }
    builder.output(values.last().unwrap());
    builder.output(&values[rng.below(values.len() as u32) as usize]);
    builder.build().unwrap()
}

fn host_leg(bytes: u64, bandwidth: u32, latency: u32) -> u64 {
    if bandwidth == 0 {
        u64::MAX / 2
    } else {
        bytes / u64::from(bandwidth) + u64::from(latency)
    }
}

fn ledger_route(registry: &Registry, bytes: u64, source: ExecutorId, target: ExecutorId) -> u64 {
    assert_ne!(source, target);
    let mut legs = Vec::new();
    if source != CPU_EXECUTOR {
        let profile = &registry.get(source).unwrap().profile;
        legs.push(host_leg(
            bytes,
            profile.device_to_host_bw,
            profile.transport_latency_ns,
        ));
    }
    if target != CPU_EXECUTOR {
        let profile = &registry.get(target).unwrap().profile;
        legs.push(host_leg(
            bytes,
            profile.host_to_device_bw,
            profile.transport_latency_ns,
        ));
    }
    legs.into_iter().fold(0, u64::saturating_add)
}

type Movement = (ExecutorId, ExecutorId, u64);

fn collect_ledger(
    graph: &Graph,
    placed: &ComputeGraph,
    registry: &Registry,
) -> (Vec<ExecutorId>, HashMap<TensorId, Vec<Movement>>, u64) {
    let mut schedule = Vec::new();
    let mut transfers: HashMap<TensorId, Vec<Movement>> = HashMap::new();
    let mut total = 0u64;
    for entry in &placed.ops {
        match entry {
            PlacedOp::Transfer {
                tensor,
                src,
                dst,
                bytes,
                timing,
            } => {
                let charge = ledger_route(registry, *bytes, src.executor, dst.executor);
                assert_eq!(timing.estimated_ns, charge);
                total = total.saturating_add(charge);
                transfers
                    .entry(*tensor)
                    .or_default()
                    .push((src.executor, dst.executor, *bytes));
            }
            PlacedOp::Compute {
                executor,
                op,
                timing,
            } => {
                schedule.push(*executor);
                let tensor = graph.tensor(op.output()).unwrap();
                let words = tensor.shape.numel().unwrap();
                let work = match op {
                    Op::Const { .. } => 0,
                    Op::Exp { .. } | Op::Tanh { .. } => 5 * words,
                    _ => words,
                };
                let p = &registry.get(*executor).unwrap().profile;
                let charge = work / u64::from(p.gflops_f32)
                    + u64::from(p.launch_overhead_ns)
                    + u64::from(p.transport_latency_ns);
                assert_eq!(timing.estimated_ns, charge);
                total = total.saturating_add(charge);
            }
            _ => {}
        }
    }

    for literal in &placed.constants {
        if literal.residency.executor != CPU_EXECUTOR {
            total = total.saturating_add(ledger_route(
                registry,
                literal.bytes.len() as u64,
                CPU_EXECUTOR,
                literal.residency.executor,
            ));
        }
    }
    (schedule, transfers, total)
}

fn expected_movements(
    graph: &Graph,
    placed: &ComputeGraph,
    schedule: &[ExecutorId],
) -> HashMap<TensorId, Vec<Movement>> {
    // Form a list of visits to each tensor, then take only boundaries between
    // consecutive equal-executor runs. This is independent of the forward
    // placement and emission loops.
    let mut visits: HashMap<TensorId, Vec<ExecutorId>> = HashMap::new();
    for (op, &executor) in graph.ops.iter().zip(schedule) {
        for input in op.inputs() {
            visits.entry(input).or_default().push(executor);
        }
    }

    let mut expected = HashMap::new();
    for (tensor, consumers) in visits {
        let mut route = vec![placed.tensor(tensor).unwrap().residency.executor];
        route.extend(consumers);
        route.dedup();
        let descriptor = graph.tensor(tensor).unwrap();
        let bytes = descriptor.shape.byte_size(descriptor.dtype).unwrap();
        let moves: Vec<_> = route
            .windows(2)
            .map(|pair| (pair[0], pair[1], bytes))
            .collect();
        if !moves.is_empty() {
            expected.insert(tensor, moves);
        }
    }
    expected
}

#[test]
fn generated_schedule_scores_match_an_independent_emitted_ledger() {
    let mut rng = Generator(0x931ca12b);
    let mut peer_moves = 0;
    let mut inline_device_literals = 0;
    for case in 0..384 {
        let graph = generated_graph(&mut rng);
        let (mut registry, _) = Registry::with_cpu(profile("cpu", &mut rng));
        for kind in ["device-a", "device-b"] {
            let mut device = profile(kind, &mut rng);
            if case % 4 != 0 {
                device.supported_ops = graph
                    .ops
                    .iter()
                    .filter(|_| rng.below(3) != 0)
                    .fold(0, |mask, op| mask | 1 << op.wire_tag());
            }
            registry.register(kind.into(), device);
        }

        let placed = plan(&graph, &registry).unwrap();
        placed.validate().unwrap();
        let (schedule, ledger, emitted_total) = collect_ledger(&graph, &placed, &registry);
        let literal_residencies = placed
            .constants
            .iter()
            .map(|literal| (literal.tensor, literal.residency))
            .collect();
        peer_moves += ledger
            .values()
            .flatten()
            .filter(|(a, b, _)| *a != CPU_EXECUTOR && *b != CPU_EXECUTOR)
            .count();
        inline_device_literals += placed
            .constants
            .iter()
            .filter(|literal| literal.residency.executor != CPU_EXECUTOR)
            .count();
        assert_eq!(
            ledger,
            expected_movements(&graph, &placed, &schedule),
            "case {case}"
        );
        assert_eq!(
            total_cost_for_placement(&graph, &registry, &schedule, &literal_residencies),
            emitted_total,
            "case {case}"
        );
    }
    assert!(
        peer_moves > 0,
        "generated cases must cover a direct peer leg"
    );
    assert!(
        inline_device_literals > 0,
        "generated cases must cover uniform device preloads"
    );
}

#[test]
fn peer_cost_saturates_with_two_unavailable_transfer_legs() {
    let mut rng = Generator(7);
    let (mut registry, _) = Registry::with_cpu(profile("cpu", &mut rng));
    let mut sender = profile("sender", &mut rng);
    sender.device_to_host_bw = 0;
    sender.launch_overhead_ns = 1;
    let sender = registry.register("sender".into(), sender);
    let mut receiver = profile("receiver", &mut rng);
    receiver.host_to_device_bw = 0;
    let receiver = registry.register("receiver".into(), receiver);
    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::F32, Shape::from(&[4]));
    let first = builder.neg(&input);
    let second = builder.neg(&first);
    builder.output(&second);
    let graph = builder.build().unwrap();
    assert_eq!(
        total_cost_for_placement(&graph, &registry, &[sender, receiver], &HashMap::new()),
        u64::MAX
    );
}
