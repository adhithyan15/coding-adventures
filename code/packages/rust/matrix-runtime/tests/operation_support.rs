use compute_ir::{ExecutorId, PlacedOp, CPU_EXECUTOR};
use matrix_ir::{DType, Graph, GraphBuilder, Op, Shape};
use matrix_runtime::{
    BackendProfile, OperationSupport, PlanError, Registry, Runtime, RuntimeError,
};

fn profile(kind: &str, speed: u32) -> BackendProfile {
    BackendProfile {
        kind: kind.into(),
        supported_ops: u32::MAX,
        supported_dtypes: u8::MAX,
        gflops_f32: speed,
        gflops_f64: speed,
        gflops_i32: speed,
        gflops_u8: speed,
        host_to_device_bw: u32::MAX,
        device_to_host_bw: u32::MAX,
        device_internal_bw: u32::MAX,
        launch_overhead_ns: 0,
        transport_latency_ns: 0,
        on_device_mib: 64,
        max_tensor_rank: 8,
        max_dim: 65_535,
    }
}

fn narrow_reduction(graph: &Graph, op: &Op) -> bool {
    match op {
        Op::ReduceSum { input, axes, .. } => {
            let rank = graph.tensor(*input).unwrap().shape.rank();
            rank == 2 && axes.as_slice() == [1]
        }
        _ => true,
    }
}

fn reduction_pipeline(axes: Vec<u32>) -> Graph {
    let mut builder = GraphBuilder::new();
    let x = builder.input(DType::F32, Shape::from(&[2, 3]));
    let y = builder.neg(&x);
    let z = builder.reduce_sum(&y, axes, false);
    builder.output(&z);
    builder.build().unwrap()
}

fn chosen(graph: &Graph, runtime: &Runtime) -> Vec<ExecutorId> {
    let plan = runtime.plan(graph).unwrap();
    plan.validate().unwrap();
    plan.ops
        .iter()
        .filter_map(|op| match op {
            PlacedOp::Compute { executor, .. } => Some(*executor),
            _ => None,
        })
        .collect()
}

#[test]
fn form_restriction_limits_greedy_and_uniform_placement() {
    let mut runtime = Runtime::new(profile("cpu", 1));
    let support: OperationSupport = narrow_reduction;
    let device =
        runtime.register_with_operation_support("unrelated-name", profile("fast", 10_000), support);
    assert_eq!(
        chosen(&reduction_pipeline(vec![0, 1]), &runtime),
        [device, CPU_EXECUTOR]
    );
    assert_eq!(
        chosen(&reduction_pipeline(vec![]), &runtime),
        [device, CPU_EXECUTOR]
    );
    assert_eq!(
        chosen(&reduction_pipeline(vec![0]), &runtime),
        [device, CPU_EXECUTOR]
    );
    assert_eq!(
        chosen(&reduction_pipeline(vec![1]), &runtime),
        [device, device]
    );

    // Refreshing costs or mask fields does not erase the local form rule.
    runtime.update_profile(device, profile("fresh", 20_000));
    assert_eq!(
        chosen(&reduction_pipeline(vec![0, 1]), &runtime),
        [device, CPU_EXECUTOR]
    );
    let mut no_operations = profile("empty", 20_000);
    no_operations.supported_ops = 0;
    runtime.update_profile(device, no_operations);
    assert_eq!(
        chosen(&reduction_pipeline(vec![1]), &runtime),
        [CPU_EXECUTOR, CPU_EXECUTOR]
    );
}

#[test]
fn legacy_cpu_fallback_keeps_coarse_mask_bypass_and_honors_local_rule() {
    let mut coarse = profile("compatibility", 1);
    coarse.supported_ops = 0;
    coarse.supported_dtypes = 0;
    let graph = reduction_pipeline(vec![]);
    let legacy = Runtime::new(coarse.clone());
    assert_eq!(chosen(&graph, &legacy), [CPU_EXECUTOR, CPU_EXECUTOR]);

    let mut restricted = Runtime::empty();
    assert_eq!(
        restricted.register_with_operation_support("cpu", coarse.clone(), narrow_reduction),
        CPU_EXECUTOR,
    );
    assert!(matches!(
        restricted.plan(&graph),
        Err(RuntimeError::Plan(PlanError::NoCapableExecutor {
            op_index: 1
        }))
    ));
    assert_eq!(
        chosen(&reduction_pipeline(vec![1]), &restricted),
        [CPU_EXECUTOR, CPU_EXECUTOR]
    );

    let mut registry = Registry::new();
    assert_eq!(
        registry.register_with_operation_support("cpu".into(), coarse, narrow_reduction),
        CPU_EXECUTOR,
    );
    assert!(matches!(
        matrix_runtime::plan(&graph, &registry),
        Err(PlanError::NoCapableExecutor { op_index: 1 })
    ));
}
