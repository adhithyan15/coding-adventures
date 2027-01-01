use compute_ir::{BufferId, ComputeGraph, PlacedOp};
use executor_protocol::{ExecutorRequest, ExecutorResponse};
use matrix_cpu::{ComputeEvent, ComputePhase, CpuExecutor};
use matrix_ir::{DType, GraphBuilder, Shape};
use matrix_runtime::Runtime;
use std::sync::{Arc, Mutex};

fn fixture(cpu: &CpuExecutor) -> ComputeGraph {
    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::F32, Shape::from(&[4]));
    let neg = builder.neg(&input);
    let out = builder.abs(&neg);
    builder.output(&out);
    let mut graph = Runtime::new(matrix_cpu::profile())
        .plan(&builder.build().unwrap())
        .unwrap();
    assert!(matches!(
        cpu.handle(ExecutorRequest::AllocBuffer { bytes: 16 }),
        ExecutorResponse::BufferAllocated {
            buffer: BufferId(1)
        }
    ));
    let data = [-1.0_f32, 0.0, 2.0, -4.0]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    assert!(matches!(
        cpu.handle(ExecutorRequest::UploadBuffer {
            buffer: BufferId(1),
            offset: 0,
            data,
        }),
        ExecutorResponse::BufferUploaded {
            buffer: BufferId(1)
        }
    ));
    for t in graph
        .inputs
        .iter_mut()
        .chain(&mut graph.tensors)
        .chain(&mut graph.outputs)
    {
        t.residency.buffer.0 += 1;
    }
    for op in &mut graph.ops {
        match op {
            PlacedOp::Alloc { residency, .. } | PlacedOp::Free { residency } => {
                residency.buffer.0 += 1;
            }
            PlacedOp::Compute { .. } => {}
            PlacedOp::Transfer { .. } => panic!("fixture uses only CPU"),
        }
    }
    graph.validate().unwrap();
    graph
}

fn compute_indices(graph: &ComputeGraph) -> Vec<u32> {
    graph
        .ops
        .iter()
        .enumerate()
        .filter(|(_, op)| matches!(op, PlacedOp::Compute { .. }))
        .map(|(index, _)| index as u32)
        .collect()
}

fn run(cpu: &CpuExecutor) -> Vec<u32> {
    let graph = fixture(cpu);
    let output = graph.outputs[0].residency.buffer;
    let expected_indices = compute_indices(&graph);
    let ExecutorResponse::DispatchDone {
        job_id: 31,
        timings,
    } = cpu.handle(ExecutorRequest::Dispatch { job_id: 31, graph })
    else {
        panic!("fixture dispatch failed");
    };
    let ExecutorResponse::BufferData { buffer, data } =
        cpu.handle(ExecutorRequest::DownloadBuffer {
            buffer: output,
            offset: 0,
            len: 16,
        })
    else {
        panic!("fixture output unavailable");
    };
    let expected: Vec<u8> = [1.0_f32, 0.0, 2.0, 4.0]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    assert_eq!(buffer, output);
    assert_eq!(data, expected);
    assert_eq!(
        timings.iter().map(|s| s.op_index).collect::<Vec<_>>(),
        expected_indices
    );
    assert!(timings.iter().all(|sample| sample.ns == 0));
    expected_indices
}

fn recording_executor() -> (CpuExecutor, Arc<Mutex<Vec<ComputeEvent>>>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let executor = CpuExecutor::new().with_compute_observer({
        let events = Arc::clone(&events);
        move |event| events.lock().unwrap().push(event)
    });
    (executor, events)
}

#[test]
fn default_preserves_protocol_timings_and_output() {
    assert_eq!(run(&CpuExecutor::new()).len(), 2);
}

#[test]
fn observer_gets_exact_job_and_operation_boundaries() {
    let (cpu, events) = recording_executor();
    let positions = run(&cpu);
    let expected: Vec<_> = positions
        .into_iter()
        .flat_map(|op_index| {
            [
                ComputePhase::Start,
                ComputePhase::Finish { succeeded: true },
            ]
            .map(|phase| ComputeEvent {
                job_id: 31,
                op_index,
                phase,
            })
        })
        .collect();
    assert_eq!(*events.lock().unwrap(), expected);
}

#[test]
fn missing_output_reports_unsuccessful_finish_and_dispatch_error() {
    let (cpu, events) = recording_executor();
    let mut graph = fixture(&cpu);
    let residency = graph.outputs[0].residency;
    graph
        .ops
        .retain(|op| !matches!(op, PlacedOp::Alloc { residency: r, .. } if *r == residency));
    let positions = compute_indices(&graph);
    assert!(matches!(
        cpu.handle(ExecutorRequest::Dispatch { job_id: 51, graph }),
        ExecutorResponse::Error {
            job_id: Some(51),
            ..
        }
    ));
    assert_eq!(
        *events.lock().unwrap(),
        [
            ComputeEvent {
                job_id: 51,
                op_index: positions[0],
                phase: ComputePhase::Start
            },
            ComputeEvent {
                job_id: 51,
                op_index: positions[0],
                phase: ComputePhase::Finish { succeeded: true }
            },
            ComputeEvent {
                job_id: 51,
                op_index: positions[1],
                phase: ComputePhase::Start
            },
            ComputeEvent {
                job_id: 51,
                op_index: positions[1],
                phase: ComputePhase::Finish { succeeded: false }
            },
        ]
    );
}

#[test]
fn configured_executor_preserves_unwind_safety_markers() {
    fn accepts<T: std::panic::UnwindSafe + std::panic::RefUnwindSafe>(_: &T) {}
    let (cpu, _) = recording_executor();
    accepts(&cpu);
    assert!(std::panic::catch_unwind(|| &cpu).is_ok());
}
