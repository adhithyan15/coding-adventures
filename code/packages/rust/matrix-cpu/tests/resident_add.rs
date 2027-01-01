use compute_ir::{
    BufferId, ComputeGraph, OpTiming, PlacedOp, PlacedTensor, Residency, CPU_EXECUTOR,
    WIRE_FORMAT_VERSION,
};
use executor_protocol::{ErrorCode, ExecutorRequest, ExecutorResponse};
use matrix_cpu::{ComputeEvent, ComputePhase, CpuExecutor};
use matrix_ir::{DType, Op, Shape, TensorId};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

const JOB: u64 = 31;
const RESULT_BYTES: usize = 24;
const CANARY: [u8; 5] = [0x19, 0x35, 0xe2, 0x40, 0xcb];
const LEFT: [u32; 6] = [
    0x3fc00000, 0x80000000, 0x00000001, 0x3f800000, 0x7f7fffff, 0xbfa00000,
];
const RIGHT: [u32; 6] = [
    0xc0100000, 0x80000000, 0x00000002, 0x33800000, 0x7f7fffff, 0x3fa00000,
];
// Dyadic sum, -0, subnormal sum, half-ULP tie, overflow, and cancellation.
const EXPECTED: [u32; 6] = [
    0xbf400000, 0x80000000, 0x00000003, 0x3f800000, 0x7f800000, 0x00000000,
];
const DOUBLE_LEFT: [u32; 6] = [
    0x40400000, 0x80000000, 0x00000002, 0x40000000, 0x7f800000, 0xc0200000,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Observation {
    Idle,
    Started {
        event: ComputeEvent,
        allocations: usize,
    },
    Finished {
        start: ComputeEvent,
        finish: ComputeEvent,
        allocations: usize,
    },
    Unexpected,
}

thread_local! {
    static OBSERVATION: Cell<Observation> = const { Cell::new(Observation::Idle) };
}

struct CountingAllocator;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn count_allocation() {
    // A const, destructor-free cell can be read by the allocator. Test
    // threads cannot contribute to one another's measurement.
    let _ = OBSERVATION.try_with(|observation| {
        if let Observation::Started { event, allocations } = observation.get() {
            observation.set(Observation::Started {
                event,
                allocations: allocations.saturating_add(1),
            });
        }
    });
}

// SAFETY: Every operation delegates unchanged to System. The TLS counter
// has no allocator effects and never panics.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_allocation();
        // SAFETY: The caller supplies the layout required by GlobalAlloc.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count_allocation();
        // SAFETY: The caller supplies the layout required by GlobalAlloc.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count_allocation();
        // SAFETY: The caller supplies the live pointer, layout, and size.
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: The caller supplies a live allocation from System and its layout.
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn observe(event: ComputeEvent) {
    OBSERVATION.with(|observation| {
        let next = match (observation.get(), event.phase) {
            (Observation::Idle, ComputePhase::Start) => Observation::Started {
                event,
                allocations: 0,
            },
            (
                Observation::Started {
                    event: start,
                    allocations,
                },
                ComputePhase::Finish { .. },
            ) => Observation::Finished {
                start,
                finish: event,
                allocations,
            },
            _ => Observation::Unexpected,
        };
        observation.set(next);
    });
}

fn bytes(words: [u32; 6]) -> Vec<u8> {
    words.into_iter().flat_map(u32::to_le_bytes).collect()
}

fn with_canary(mut bytes: Vec<u8>) -> Vec<u8> {
    bytes.extend(CANARY);
    bytes
}

fn reserve(cpu: &CpuExecutor, data: Vec<u8>) -> BufferId {
    let response = cpu.handle(ExecutorRequest::AllocBuffer {
        bytes: data.len() as u64,
    });
    let ExecutorResponse::BufferAllocated { buffer } = response else {
        panic!("expected BufferAllocated, got {response:?}");
    };
    assert_eq!(
        cpu.handle(ExecutorRequest::UploadBuffer {
            buffer,
            offset: 0,
            data
        }),
        ExecutorResponse::BufferUploaded { buffer }
    );
    buffer
}

fn read(cpu: &CpuExecutor, buffer: BufferId, expected: Vec<u8>) {
    assert_eq!(
        cpu.handle(ExecutorRequest::DownloadBuffer {
            buffer,
            offset: 0,
            len: expected.len() as u64,
        }),
        ExecutorResponse::BufferData {
            buffer,
            data: expected
        }
    );
}

fn add_graph(shape: [u32; 2], left: BufferId, right: BufferId, output: BufferId) -> ComputeGraph {
    let tensor = |id, buffer| PlacedTensor {
        id: TensorId(id),
        dtype: DType::F32,
        shape: Shape::from(&shape),
        residency: Residency {
            executor: CPU_EXECUTOR,
            buffer,
        },
    };
    let tensors = vec![tensor(0, left), tensor(1, right), tensor(2, output)];
    ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: tensors[..2].to_vec(),
        outputs: tensors[2..].to_vec(),
        constants: Vec::new(),
        ops: vec![PlacedOp::Compute {
            op: Op::Add {
                lhs: TensorId(0),
                rhs: TensorId(1),
                output: TensorId(2),
            },
            executor: CPU_EXECUTOR,
            timing: OpTiming { estimated_ns: 0 },
        }],
        tensors,
    }
}

fn dispatch(cpu: &CpuExecutor, graph: ComputeGraph, succeeded: bool) -> (ExecutorResponse, usize) {
    assert_eq!(OBSERVATION.replace(Observation::Idle), Observation::Idle);
    let result = cpu.handle(ExecutorRequest::Dispatch { job_id: JOB, graph });
    let observed = OBSERVATION.replace(Observation::Idle);
    let Observation::Finished {
        start,
        finish,
        allocations,
    } = observed
    else {
        panic!("expected a complete Compute observation, got {observed:?}");
    };
    assert_eq!(
        start,
        ComputeEvent {
            job_id: JOB,
            op_index: 0,
            phase: ComputePhase::Start
        }
    );
    assert_eq!(
        finish,
        ComputeEvent {
            job_id: JOB,
            op_index: 0,
            phase: ComputePhase::Finish { succeeded },
        }
    );
    (result, allocations)
}

#[test]
fn resident_add_allocates_nothing_during_compute_and_keeps_destination_tail() {
    let cpu = CpuExecutor::new().with_compute_observer(observe);
    let left = reserve(&cpu, bytes(LEFT));
    let right = reserve(&cpu, bytes(RIGHT));
    let output = reserve(&cpu, with_canary(vec![0xa5; RESULT_BYTES]));
    let (response, allocations) = dispatch(&cpu, add_graph([2, 3], left, right, output), true);
    assert!(matches!(
        response,
        ExecutorResponse::DispatchDone { job_id: JOB, .. }
    ));
    read(&cpu, output, with_canary(bytes(EXPECTED)));
    read(&cpu, left, bytes(LEFT));
    read(&cpu, right, bytes(RIGHT));
    assert_eq!(
        allocations, 0,
        "resident Add must allocate nothing during Compute"
    );
}

#[test]
fn larger_resident_add_also_allocates_nothing_during_compute() {
    let cpu = CpuExecutor::new().with_compute_observer(observe);
    let mut lhs = Vec::new();
    let mut rhs = Vec::new();
    let mut expected = Vec::new();
    // Multiples of 1/8 in this range sum exactly in binary32.
    for index in 0..4096 {
        let a = (index * 17 % 293) - 146;
        let b = (index * 43 % 229) - 114;
        lhs.extend((a as f32 * 0.125).to_le_bytes());
        rhs.extend((b as f32 * 0.125).to_le_bytes());
        expected.extend(((a + b) as f32 * 0.125).to_le_bytes());
    }
    let left = reserve(&cpu, lhs);
    let right = reserve(&cpu, rhs);
    let output = reserve(&cpu, with_canary(vec![0xa5; expected.len()]));
    let (response, allocations) = dispatch(&cpu, add_graph([32, 128], left, right, output), true);
    assert!(matches!(
        response,
        ExecutorResponse::DispatchDone { job_id: JOB, .. }
    ));
    read(&cpu, output, with_canary(expected));
    assert_eq!(
        allocations, 0,
        "resident Add must allocate nothing during Compute"
    );
}

#[test]
fn resident_add_keeps_in_place_output_supported_for_either_operand() {
    for overwrite_left in [true, false] {
        let cpu = CpuExecutor::new().with_compute_observer(observe);
        let left = reserve(&cpu, bytes(LEFT));
        let right = reserve(&cpu, bytes(RIGHT));
        let (output, untouched, prior) = if overwrite_left {
            (left, right, RIGHT)
        } else {
            (right, left, LEFT)
        };
        let (response, _) = dispatch(&cpu, add_graph([2, 3], left, right, output), true);
        assert!(matches!(
            response,
            ExecutorResponse::DispatchDone { job_id: JOB, .. }
        ));
        read(&cpu, output, bytes(EXPECTED));
        read(&cpu, untouched, bytes(prior));
    }
}

#[test]
fn resident_add_keeps_repeated_input_supported() {
    let cpu = CpuExecutor::new().with_compute_observer(observe);
    let input = reserve(&cpu, bytes(LEFT));
    let output = reserve(&cpu, with_canary(vec![0xa5; RESULT_BYTES]));
    let (response, _) = dispatch(&cpu, add_graph([2, 3], input, input, output), true);
    assert!(matches!(
        response,
        ExecutorResponse::DispatchDone { job_id: JOB, .. }
    ));
    read(&cpu, output, with_canary(bytes(DOUBLE_LEFT)));
    read(&cpu, input, bytes(LEFT));
}

#[test]
fn resident_add_leaves_the_entire_undersized_destination_unchanged() {
    let cpu = CpuExecutor::new().with_compute_observer(observe);
    let left = reserve(&cpu, bytes(LEFT));
    let right = reserve(&cpu, bytes(RIGHT));
    let prior = vec![0xa5; RESULT_BYTES - 1];
    let output = reserve(&cpu, prior.clone());
    let (response, _) = dispatch(&cpu, add_graph([2, 3], left, right, output), false);
    assert!(matches!(
        response,
        ExecutorResponse::Error {
            code: ErrorCode::RUNTIME_ERROR,
            job_id: Some(JOB),
            ..
        }
    ));
    read(&cpu, output, prior);
    read(&cpu, left, bytes(LEFT));
    read(&cpu, right, bytes(RIGHT));
}

#[test]
fn resident_add_preserves_refusal_for_misindexed_tensor_descriptors() {
    let cpu = CpuExecutor::new().with_compute_observer(observe);
    let left = reserve(&cpu, bytes(LEFT));
    let right = reserve(&cpu, bytes(RIGHT));
    // An unvalidated local request must preserve the ordinary evaluator's
    // missing-tensor error when a descriptor declares an unknown ID.
    let prior = with_canary(vec![0xa5; RESULT_BYTES]);
    let output = reserve(&cpu, prior.clone());
    for slot in 0..3 {
        let mut graph = add_graph([2, 3], left, right, output);
        graph.tensors[slot].id = TensorId(99);
        let (response, _) = dispatch(&cpu, graph, false);
        let ExecutorResponse::Error {
            code: ErrorCode::RUNTIME_ERROR,
            job_id: Some(JOB),
            message,
        } = response
        else {
            panic!("expected the missing-tensor dispatch error, got {response:?}");
        };
        assert!(message.contains("tensor 99 not in graph"), "{message}");
        read(&cpu, output, prior.clone());
    }
    read(&cpu, left, bytes(LEFT));
    read(&cpu, right, bytes(RIGHT));
}
