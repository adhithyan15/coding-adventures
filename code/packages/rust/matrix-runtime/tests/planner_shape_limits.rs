use compute_ir::{ExecutorId, PlacedOp, CPU_EXECUTOR};
use matrix_ir::{DType, Graph, GraphBuilder, Op, Shape};
use matrix_runtime::{BackendProfile, PlanError, Runtime, RuntimeError};

fn profile(name: &str, rate: u32, rank: u8, dim: u32) -> BackendProfile {
    BackendProfile {
        kind: name.to_owned(),
        supported_ops: u32::MAX,
        supported_dtypes: 0x27,
        gflops_f32: rate,
        gflops_f64: rate,
        gflops_u8: rate,
        gflops_i32: rate,
        host_to_device_bw: u32::MAX,
        device_to_host_bw: u32::MAX,
        device_internal_bw: u32::MAX,
        launch_overhead_ns: 0,
        transport_latency_ns: 0,
        on_device_mib: 1024,
        max_tensor_rank: rank,
        max_dim: dim,
    }
}

fn cpu() -> BackendProfile {
    let mut cpu = profile("cpu", 1, 16, u32::MAX);
    // Keep even one-word operations strictly cheaper on the injected
    // executor so capability rejection, rather than a cost tie, wins.
    cpu.launch_overhead_ns = 100;
    cpu
}

fn runtime(gpu: BackendProfile) -> (Runtime, ExecutorId) {
    let mut runtime = Runtime::new(cpu());
    let id = runtime.register("injected-gpu", gpu);
    (runtime, id)
}

fn compute_executor(runtime: &Runtime, graph: &Graph) -> ExecutorId {
    let plan = runtime.plan(graph).unwrap();
    plan.validate().unwrap();
    let placed: Vec<_> = plan
        .ops
        .iter()
        .filter_map(|op| match op {
            PlacedOp::Compute { executor, .. } => Some(*executor),
            _ => None,
        })
        .collect();
    assert_eq!(placed.len(), 1);
    placed[0]
}

fn matmul(k: u32) -> Graph {
    let mut g = GraphBuilder::new();
    let a = g.input(DType::F32, Shape::from(&[2, k]));
    let b = g.input(DType::F32, Shape::from(&[k, 2]));
    let out = g.matmul(&a, &b);
    g.output(&out);
    g.build().unwrap()
}

#[test]
fn operand_dimensions_at_the_cap_route_to_gpu_and_above_it_to_cpu() {
    let (mut runtime, gpu) = runtime(profile("gpu", 10_000, 2, 2));
    let legal = matmul(2);
    let wider = matmul(3);
    let snapshot = wider.clone();
    // Both results are [2,2]. Only the latter operands exceed max_dim.
    assert_eq!(compute_executor(&runtime, &legal), gpu);
    assert_eq!(compute_executor(&runtime, &wider), CPU_EXECUTOR);
    assert_eq!(wider, snapshot);

    runtime.update_profile(gpu, profile("gpu", 10_000, 2, 3));
    assert_eq!(compute_executor(&runtime, &wider), gpu);
}

#[test]
fn result_dimensions_are_checked_independently_of_operands() {
    let (runtime, gpu) = runtime(profile("gpu", 10_000, 2, 2));
    for (rows, expected) in [(2, gpu), (3, CPU_EXECUTOR)] {
        let mut g = GraphBuilder::new();
        let input = g.input(DType::F32, Shape::from(&[1, 2]));
        let out = g.broadcast(&input, Shape::from(&[rows, 2]));
        g.output(&out);
        assert_eq!(compute_executor(&runtime, &g.build().unwrap()), expected);
    }
}

#[test]
fn cap_applies_to_the_rank_of_both_operands_and_outputs() {
    let (runtime, gpu) = runtime(profile("gpu", 10_000, 2, 8));
    let mut reduction = GraphBuilder::new();
    let operand = reduction.input(DType::F32, Shape::from(&[2, 2, 2]));
    let smaller = reduction.reduce_sum(&operand, vec![2], false);
    reduction.output(&smaller);
    assert_eq!(
        compute_executor(&runtime, &reduction.build().unwrap()),
        CPU_EXECUTOR
    );

    for (dims, expected) in [(&[2, 2][..], gpu), (&[1, 2, 2][..], CPU_EXECUTOR)] {
        let mut reshape = GraphBuilder::new();
        let operand = reshape.input(DType::F32, Shape::from(&[4]));
        let result = reshape.reshape(&operand, Shape::from(dims));
        reshape.output(&result);
        assert_eq!(
            compute_executor(&runtime, &reshape.build().unwrap()),
            expected
        );
    }
}

#[test]
fn rank_zero_tensor_fits_a_scalar_only_executor() {
    let (runtime, gpu) = runtime(profile("gpu", 10_000, 0, 0));
    let mut g = GraphBuilder::new();
    let scalar = g.input(DType::F32, Shape::scalar());
    let out = g.neg(&scalar);
    g.output(&out);
    assert_eq!(compute_executor(&runtime, &g.build().unwrap()), gpu);
}

#[test]
fn shape_ceiling_does_not_change_mixed_cast_dtype_filtering() {
    let mut gpu_profile = profile("gpu", 10_000, 1, 2);
    gpu_profile.supported_dtypes = 1 << DType::F32.wire_tag();
    let (runtime, gpu) = runtime(gpu_profile);
    for (dim, expected) in [(2, gpu), (3, CPU_EXECUTOR)] {
        let mut g = GraphBuilder::new();
        let source = g.input(DType::F64, Shape::from(&[dim]));
        let cast = g.cast(&source, DType::F32);
        g.output(&cast);
        assert_eq!(compute_executor(&runtime, &g.build().unwrap()), expected);
    }
}

#[test]
fn cpu_coarse_mask_fallback_still_requires_a_compatible_shape() {
    let mut cpu_profile = profile("cpu", 1, 2, 3);
    cpu_profile.supported_ops = 0;
    cpu_profile.supported_dtypes = 0;
    let mut runtime = Runtime::new(cpu_profile.clone());
    runtime.register("injected-gpu", profile("gpu", 10_000, 2, 2));
    let graph = matmul(3);

    assert_eq!(compute_executor(&runtime, &graph), CPU_EXECUTOR);
    cpu_profile.max_dim = 2;
    runtime.update_profile(CPU_EXECUTOR, cpu_profile);
    assert!(matches!(
        runtime.plan(&graph),
        Err(RuntimeError::Plan(PlanError::NoCapableExecutor {
            op_index: 0
        }))
    ));
}

#[test]
fn uniform_fast_target_cannot_revive_a_shape_rejected_operation() {
    let (runtime, gpu) = runtime(profile("gpu", 10_000, 2, 2));
    let mut g = GraphBuilder::new();
    let a = g.input(DType::F32, Shape::from(&[2, 3]));
    let b = g.input(DType::F32, Shape::from(&[3, 2]));
    let first = g.matmul(&a, &b);
    let second = g.neg(&first);
    g.output(&second);
    let plan = runtime.plan(&g.build().unwrap()).unwrap();
    plan.validate().unwrap();

    let actual: Vec<_> = plan
        .ops
        .iter()
        .filter_map(|p| match p {
            PlacedOp::Compute { op, executor, .. } => Some((op, *executor)),
            _ => None,
        })
        .collect();
    assert_eq!(actual.len(), 2);
    assert!(matches!(actual[0], (Op::MatMul { .. }, CPU_EXECUTOR)));
    assert!(matches!(actual[1], (Op::Neg { .. }, id) if id == CPU_EXECUTOR || id == gpu));
}

#[test]
fn no_capable_device_reports_the_first_shape_incompatible_operation() {
    let mut runtime = Runtime::new(profile("cpu", 1, 2, 2));
    runtime.register("injected-gpu", profile("gpu", 10_000, 2, 2));
    let mut g = GraphBuilder::new();
    let input = g.input(DType::F32, Shape::from(&[1, 2]));
    let first = g.neg(&input);
    let over = g.broadcast(&first, Shape::from(&[3, 2]));
    g.output(&over);
    assert!(matches!(
        runtime.plan(&g.build().unwrap()),
        Err(RuntimeError::Plan(PlanError::NoCapableExecutor {
            op_index: 1
        }))
    ));
}
