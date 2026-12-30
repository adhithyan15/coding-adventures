//! Exercise the actual Apple registration path without requiring a physical GPU.
#![cfg(target_vendor = "apple")]

use compute_ir::{ExecutorId, PlacedOp, CPU_EXECUTOR};
use matrix_ir::{DType, GraphBuilder, Shape, Tensor};
use matrix_runtime::{BackendProfile, PlanError, Runtime, RuntimeError};

type Reduction = fn(&mut GraphBuilder, &Tensor, Vec<u32>, bool) -> Tensor;

fn fast_profile() -> BackendProfile {
    let mut result = matrix_metal::profile();
    // Keep advertised capabilities and make costs deterministic for tiny cases.
    result.launch_overhead_ns = 0;
    result.transport_latency_ns = 0;
    result.host_to_device_bw = u32::MAX;
    result.device_to_host_bw = u32::MAX;
    result
}

fn runtime() -> (Runtime, ExecutorId) {
    let mut cpu = fast_profile();
    cpu.kind = "cpu".into();
    cpu.gflops_f32 = 1;
    let mut runtime = Runtime::new(cpu);
    let device = matrix_metal::register(&mut runtime);
    assert_ne!(device, CPU_EXECUTOR);
    runtime.update_profile(device, fast_profile());
    (runtime, device)
}

#[test]
fn actual_registration_filters_reduction_forms_across_ranks_and_axes() {
    let (mut runtime, device) = runtime();
    for reduce in [
        GraphBuilder::reduce_sum as Reduction,
        GraphBuilder::reduce_max,
        GraphBuilder::reduce_mean,
    ] {
        for rank in 0..=5 {
            let mut forms: Vec<_> = (0..rank as u32).map(|axis| vec![axis]).collect();
            forms.push(vec![]);
            if rank >= 2 {
                forms.push(vec![0, rank as u32 - 1]);
            }
            for axes in forms {
                for keep_dims in [false, true] {
                    let supported = (1..=4).contains(&rank) && axes.len() == 1;
                    let mut builder = GraphBuilder::new();
                    let input = builder.input(DType::F32, Shape::from(&vec![2; rank][..]));
                    let output = reduce(&mut builder, &input, axes.clone(), keep_dims);
                    builder.output(&output);
                    let graph = builder.build().unwrap();
                    let placed = runtime.plan(&graph).unwrap();
                    placed.validate().unwrap();
                    let executor = placed
                        .ops
                        .iter()
                        .find_map(|op| match op {
                            PlacedOp::Compute { executor, .. } => Some(*executor),
                            _ => None,
                        })
                        .unwrap();
                    let expected = if supported { device } else { CPU_EXECUTOR };
                    assert_eq!(
                        executor, expected,
                        "rank {rank}, axes {axes:?}, keep_dims {keep_dims}"
                    );
                    if !supported {
                        runtime.set_healthy(CPU_EXECUTOR, false);
                        assert!(matches!(
                            runtime.plan(&graph),
                            Err(RuntimeError::Plan(PlanError::NoCapableExecutor {
                                op_index: 0
                            }))
                        ));
                        runtime.set_healthy(CPU_EXECUTOR, true);
                    }
                }
            }
        }
    }
}
