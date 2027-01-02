use compute_ir::{ExecutorId, PlacedOp};
use matrix_ir::{DType, Graph, GraphBuilder, Shape};
use matrix_runtime::{
    availability_snapshot::{
        plan_with_availability_snapshot, AvailabilityPlanError, AvailabilitySnapshotError,
        BufferAvailabilityReading,
    },
    plan, BackendProfile, MemoryPlanError, Registry, CPU_EXECUTOR,
};
use std::{cell::Cell, convert::Infallible};

const GPU: ExecutorId = ExecutorId(1);
const OTHER: ExecutorId = ExecutorId(2);
const EPOCH: u64 = 27;

fn profile() -> BackendProfile {
    BackendProfile {
        kind: "fixture".into(),
        supported_ops: u32::MAX,
        supported_dtypes: 1,
        gflops_f32: 10,
        gflops_f64: 0,
        gflops_u8: 0,
        gflops_i32: 0,
        host_to_device_bw: 100,
        device_to_host_bw: 100,
        device_internal_bw: 100,
        launch_overhead_ns: 0,
        transport_latency_ns: 0,
        on_device_mib: 1,
        max_tensor_rank: 4,
        max_dim: 1024,
    }
}

fn graph() -> Graph {
    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::F32, Shape::from(&[1]));
    let value = builder.neg(&input);
    builder.output(&value);
    builder.build().unwrap()
}

fn reading(
    executor: ExecutorId,
    limit: u64,
    occupied: u64,
    reserved: u64,
) -> BufferAvailabilityReading {
    BufferAvailabilityReading {
        executor,
        epoch: EPOCH,
        capacity_bytes: limit,
        occupied_bytes: occupied,
        reserved_bytes: reserved,
    }
}

fn use_readings(
    graph: &Graph,
    registry: &Registry,
    readings: Vec<BufferAvailabilityReading>,
) -> Result<compute_ir::ComputeGraph, AvailabilityPlanError<Infallible>> {
    plan_with_availability_snapshot(graph, registry, EPOCH, |_| Ok(readings))
}

#[test]
fn includes_cpu_ingress_when_cpu_compute_is_unhealthy() {
    let (mut registry, _) = Registry::with_cpu(profile());
    assert_eq!(registry.register("gpu".into(), profile()), GPU);
    assert_eq!(registry.register("offline".into(), profile()), OTHER);
    registry.set_healthy(CPU_EXECUTOR, false);
    registry.set_healthy(OTHER, false);
    let graph = graph();
    let calls = Cell::new(0);
    let result = plan_with_availability_snapshot(&graph, &registry, EPOCH, |required| {
        calls.set(calls.get() + 1);
        assert_eq!(required, [CPU_EXECUTOR, GPU]);
        Ok::<_, Infallible>(vec![
            reading(GPU, 30, 13, 9),
            reading(CPU_EXECUTOR, 19, 7, 8),
        ])
    })
    .unwrap();
    assert_eq!(calls.get(), 1);
    assert_eq!(result, plan(&graph, &registry).unwrap());
    assert!(result.ops.iter().any(|op| matches!(op, PlacedOp::Transfer { src, dst, bytes: 4, .. } if src.executor == CPU_EXECUTOR && dst.executor == GPU)));
    assert!(matches!(
        use_readings(&graph, &registry, vec![reading(GPU, 8, 0, 0)]),
        Err(AvailabilityPlanError::Snapshot(
            AvailabilitySnapshotError::MissingExecutor {
                executor: CPU_EXECUTOR
            }
        ))
    ));
    assert!(matches!(
        use_readings(
            &graph,
            &registry,
            vec![reading(CPU_EXECUTOR, 4, 0, 0), reading(GPU, 8, 0, 1)]
        ),
        Err(AvailabilityPlanError::Planning(
            MemoryPlanError::BudgetExceeded {
                executor: GPU,
                required_peak_bytes: 8,
                available_bytes: 7
            }
        ))
    ));
}

#[test]
fn a_missing_healthy_executor_is_never_unrestricted() {
    let (mut registry, _) = Registry::with_cpu(profile());
    registry.register("gpu".into(), profile());
    registry.register("another".into(), profile());
    let graph = graph();
    let calls = Cell::new(0);
    let result = plan_with_availability_snapshot(&graph, &registry, EPOCH, |required| {
        calls.set(calls.get() + 1);
        assert_eq!(required, [CPU_EXECUTOR, GPU, OTHER]);
        Ok::<_, Infallible>(vec![reading(CPU_EXECUTOR, 8, 0, 0)])
    });
    assert_eq!(calls.get(), 1);
    assert!(matches!(
        result,
        Err(AvailabilityPlanError::Snapshot(
            AvailabilitySnapshotError::MissingExecutor { executor: GPU }
        ))
    ));
}

#[test]
fn acquisition_and_validation_fail_before_planning() {
    let (registry, _) = Registry::with_cpu(profile());
    let mut invalid_graph = graph();
    invalid_graph.tensors.clear();
    let calls = Cell::new(0);
    let failed = plan_with_availability_snapshot(&invalid_graph, &registry, EPOCH, |required| {
        assert_eq!(required, [CPU_EXECUTOR]);
        calls.set(calls.get() + 1);
        Err("provider lost snapshot")
    });
    assert!(matches!(
        failed,
        Err(AvailabilityPlanError::Capture("provider lost snapshot"))
    ));
    assert_eq!(calls.get(), 1);
    let stale = BufferAvailabilityReading {
        epoch: EPOCH - 1,
        ..reading(CPU_EXECUTOR, 0, 1, 1)
    };
    assert!(matches!(
        use_readings(&invalid_graph, &registry, vec![stale]),
        Err(AvailabilityPlanError::Snapshot(
            AvailabilitySnapshotError::EpochMismatch {
                executor: CPU_EXECUTOR,
                expected_epoch: EPOCH,
                observed_epoch: 26,
            }
        ))
    ));
    assert!(matches!(
        use_readings(
            &invalid_graph,
            &registry,
            vec![reading(CPU_EXECUTOR, 8, 0, 0)]
        ),
        Err(AvailabilityPlanError::Planning(
            MemoryPlanError::IngressMetadataMismatch { .. }
        ))
    ));
}

#[test]
fn refuses_unknown_and_duplicate_readings_before_reading_contents() {
    let (registry, _) = Registry::with_cpu(profile());
    let graph = graph();
    let malformed = BufferAvailabilityReading {
        epoch: 0,
        ..reading(CPU_EXECUTOR, 0, 1, 1)
    };
    assert!(matches!(
        use_readings(
            &graph,
            &registry,
            vec![reading(CPU_EXECUTOR, 8, 0, 0), malformed]
        ),
        Err(AvailabilityPlanError::Snapshot(
            AvailabilitySnapshotError::DuplicateExecutor {
                executor: CPU_EXECUTOR
            }
        ))
    ));
    assert!(matches!(
        use_readings(
            &graph,
            &registry,
            vec![BufferAvailabilityReading {
                executor: GPU,
                ..malformed
            }]
        ),
        Err(AvailabilityPlanError::Snapshot(
            AvailabilitySnapshotError::UnexpectedExecutor { executor: GPU }
        ))
    ));
}

#[test]
fn capacity_arithmetic_matches_widened_integer_reference() {
    let (registry, _) = Registry::with_cpu(profile());
    let graph = graph();
    let expected = plan(&graph, &registry).unwrap();
    let values = [
        0,
        1,
        3,
        4,
        7,
        8,
        9,
        16,
        u64::MAX / 2,
        u64::MAX - 8,
        u64::MAX - 1,
        u64::MAX,
    ];
    for capacity in values {
        for occupied in values {
            for reserved in values {
                let used = u128::from(occupied) + u128::from(reserved);
                let outcome = use_readings(
                    &graph,
                    &registry,
                    vec![reading(CPU_EXECUTOR, capacity, occupied, reserved)],
                );
                match u128::from(capacity).checked_sub(used) {
                    None => assert!(matches!(
                        outcome,
                        Err(AvailabilityPlanError::Snapshot(AvailabilitySnapshotError::Overcommitted {
                            executor: CPU_EXECUTOR, capacity_bytes, occupied_bytes, reserved_bytes,
                        })) if (capacity_bytes, occupied_bytes, reserved_bytes) == (capacity, occupied, reserved)
                    )),
                    Some(free) if free < 8 => assert!(matches!(
                        outcome,
                        Err(AvailabilityPlanError::Planning(MemoryPlanError::BudgetExceeded {
                            executor: CPU_EXECUTOR, required_peak_bytes: 8, available_bytes,
                        })) if u128::from(available_bytes) == free
                    )),
                    Some(_) => assert_eq!(outcome.unwrap(), expected),
                }
            }
        }
    }
}

#[test]
fn checks_cpu_capacity_even_when_all_compute_is_elsewhere() {
    let (mut registry, _) = Registry::with_cpu(profile());
    registry.register("gpu".into(), profile());
    registry.set_healthy(CPU_EXECUTOR, false);
    assert!(matches!(
        use_readings(
            &graph(),
            &registry,
            vec![reading(CPU_EXECUTOR, 3, 0, 0), reading(GPU, 8, 0, 0)],
        ),
        Err(AvailabilityPlanError::Planning(
            MemoryPlanError::BudgetExceeded {
                executor: CPU_EXECUTOR,
                required_peak_bytes: 4,
                available_bytes: 3,
            }
        ))
    ));
}

#[test]
fn an_empty_registry_still_requests_host_ingress_before_placement() {
    let registry = Registry::new();
    let graph = graph();
    let outcome = plan_with_availability_snapshot(&graph, &registry, EPOCH, |required| {
        assert_eq!(required, [CPU_EXECUTOR]);
        Ok::<_, Infallible>(vec![reading(CPU_EXECUTOR, 8, 0, 0)])
    });
    assert!(matches!(
        outcome,
        Err(AvailabilityPlanError::Planning(MemoryPlanError::Planning(
            matrix_runtime::PlanError::EmptyRegistry
        )))
    ));
    assert!(matches!(
        use_readings(&graph, &registry, Vec::new()),
        Err(AvailabilityPlanError::Snapshot(
            AvailabilitySnapshotError::MissingExecutor {
                executor: CPU_EXECUTOR
            }
        ))
    ));
}

#[test]
fn placement_exclusion_reuses_the_same_capture() {
    let mut cpu = profile();
    cpu.gflops_f32 = 1;
    let (mut registry, _) = Registry::with_cpu(cpu);
    let mut gpu = profile();
    gpu.gflops_f32 = 1000;
    gpu.host_to_device_bw = 10_000;
    assert_eq!(registry.register("gpu".into(), gpu), GPU);
    let mut builder = GraphBuilder::new();
    let mut tensor = builder.input(DType::F32, Shape::from(&[16]));
    for _ in 0..4 {
        tensor = builder.neg(&tensor);
    }
    builder.output(&tensor);
    let graph = builder.build().unwrap();
    assert!(plan(&graph, &registry)
        .unwrap()
        .ops
        .iter()
        .any(|op| matches!(op, PlacedOp::Compute { executor: GPU, .. })));
    let calls = Cell::new(0);
    let placed = plan_with_availability_snapshot(&graph, &registry, EPOCH, |_| {
        calls.set(calls.get() + 1);
        Ok::<_, Infallible>(vec![
            reading(CPU_EXECUTOR, 128, 0, 0),
            reading(GPU, 127, 0, 0),
        ])
    })
    .unwrap();
    assert_eq!(calls.get(), 1);
    assert!(placed.ops.iter().all(|op| !matches!(
        op,
        PlacedOp::Transfer { .. } | PlacedOp::Compute { executor: GPU, .. }
    )));
}
