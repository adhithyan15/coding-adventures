use compute_ir::BufferId;
use executor_protocol::{ErrorCode, ExecutorRequest, ExecutorResponse};
use matrix_cpu::{BufferStore, CpuExecutor};
use std::panic::{catch_unwind, panic_any, AssertUnwindSafe};
use std::sync::{Arc, Mutex};

const HANDLE: u64 = 77;
const JOB: u64 = 90;
const SCRATCH: BufferId = BufferId(1000);

fn seeded(executor: &CpuExecutor, data: &[u8]) -> BufferId {
    let ExecutorResponse::BufferAllocated { buffer } =
        executor.handle(ExecutorRequest::AllocBuffer {
            bytes: data.len() as u64,
        })
    else {
        panic!("could not allocate test buffer");
    };
    assert!(matches!(
        executor.handle(ExecutorRequest::UploadBuffer {
            buffer,
            offset: 0,
            data: data.to_vec()
        }),
        ExecutorResponse::BufferUploaded { .. }
    ));
    buffer
}

fn dispatch(
    executor: &CpuExecutor,
    inputs: Vec<BufferId>,
    outputs: Vec<BufferId>,
) -> ExecutorResponse {
    executor.handle(ExecutorRequest::DispatchSpecialised {
        job_id: JOB,
        handle: HANDLE,
        inputs,
        outputs,
    })
}

fn download(executor: &CpuExecutor, buffer: BufferId, len: u64) -> Option<Vec<u8>> {
    match executor.handle(ExecutorRequest::DownloadBuffer {
        buffer,
        offset: 0,
        len,
    }) {
        ExecutorResponse::BufferData { data, .. } => Some(data),
        ExecutorResponse::Error { .. } => None,
        response => panic!("unexpected readback: {response:?}"),
    }
}

fn assert_buffer(executor: &CpuExecutor, buffer: BufferId, expected: Option<&[u8]>) {
    if let Some(expected) = expected {
        assert_eq!(
            download(executor, buffer, expected.len() as u64).as_deref(),
            Some(expected)
        );
        assert_eq!(download(executor, buffer, expected.len() as u64 + 1), None);
    } else {
        assert_eq!(download(executor, buffer, 0), None);
    }
}

fn assert_runtime_error(response: ExecutorResponse, detail: &str) {
    let ExecutorResponse::Error {
        code,
        job_id,
        message,
    } = response
    else {
        panic!("expected runtime error: {response:?}");
    };
    assert_eq!(code, ErrorCode::RUNTIME_ERROR);
    assert_eq!(job_id, Some(JOB));
    assert!(message.contains(detail), "{message}");
}

#[test]
fn error_restores_payloads_lengths_frees_and_new_ids() {
    let executor = CpuExecutor::new();
    let input_output = seeded(&executor, &[1, 2]);
    let unrelated = seeded(&executor, &[3, 4, 5]);
    let removed = seeded(&executor, &[]);
    executor.install_specialised(
        HANDLE,
        Box::new(move |buffers, inputs, outputs| {
            assert_eq!(inputs, &[input_output]);
            assert_eq!(outputs, &[input_output, input_output]);
            buffers.get_mut(inputs[0])?[1] = 21;
            buffers.write(outputs[0], 0, &[22])?;
            buffers.alloc(unrelated, 1);
            buffers.write(unrelated, 0, &[23])?;
            buffers.free(removed);
            buffers.alloc(SCRATCH, 2);
            Err("injected kernel error".into())
        }),
    );
    assert_runtime_error(
        dispatch(
            &executor,
            vec![input_output],
            vec![input_output, input_output],
        ),
        "injected kernel error",
    );

    assert_buffer(&executor, input_output, Some(&[1, 2]));
    assert_buffer(&executor, unrelated, Some(&[3, 4, 5]));
    assert_buffer(&executor, removed, Some(&[]));
    assert_buffer(&executor, SCRATCH, None);

    executor.install_specialised(
        HANDLE,
        Box::new(|buffers, inputs, outputs| {
            let restored = buffers.read(inputs[0], 0, 2)?;
            buffers.write(outputs[0], 0, &[restored[1], restored[0]])?;
            Ok(vec![])
        }),
    );
    assert!(matches!(
        dispatch(&executor, vec![input_output], vec![input_output]),
        ExecutorResponse::DispatchDone { job_id: JOB, .. }
    ));
    assert_buffer(&executor, input_output, Some(&[2, 1]));
}

#[test]
fn panic_can_move_the_working_store_out_without_publishing_it() {
    let executor = CpuExecutor::new();
    let output = seeded(&executor, &[8, 9]);
    let escaped = Arc::new(Mutex::new(None));
    let destination = Arc::clone(&escaped);
    executor.install_specialised(
        HANDLE,
        Box::new(move |buffers, _, outputs| {
            buffers.write(outputs[0], 0, &[23, 24])?;
            *destination.lock().unwrap() = Some(std::mem::take(buffers));
            buffers.alloc(SCRATCH, 3);
            panic!("panic after moving the working buffer store");
        }),
    );
    assert_runtime_error(
        dispatch(&executor, vec![], vec![output]),
        "panic after moving",
    );
    assert_buffer(&executor, output, Some(&[8, 9]));
    assert_buffer(&executor, SCRATCH, None);
    let mut escaped = escaped.lock().unwrap().take().unwrap();
    assert_eq!(escaped.get(output).unwrap(), [23, 24]);
    escaped.get_mut(output).unwrap()[0] = 60;
    assert_buffer(&executor, output, Some(&[8, 9]));
}

#[test]
fn success_retains_unrestricted_store_behavior() {
    let executor = CpuExecutor::new();
    let declared = seeded(&executor, &[1, 2]);
    let unrelated = seeded(&executor, &[3, 4]);
    let removed = seeded(&executor, &[5]);
    executor.install_specialised(
        HANDLE,
        Box::new(move |buffers, _, _| {
            assert_eq!(buffers.len(), 3);
            assert_eq!(buffers.get(unrelated)?, [3, 4]);
            buffers.write(unrelated, 0, &[6])?;
            buffers.alloc(declared, 1);
            buffers.free(removed);
            buffers.alloc(SCRATCH, 2);
            Ok(vec![])
        }),
    );
    assert!(matches!(
        dispatch(&executor, vec![], vec![declared]),
        ExecutorResponse::DispatchDone { job_id: JOB, .. }
    ));
    assert_buffer(&executor, declared, Some(&[0]));
    assert_buffer(&executor, unrelated, Some(&[6, 4]));
    assert_buffer(&executor, removed, None);
    assert_buffer(&executor, SCRATCH, Some(&[0, 0]));

    executor.install_specialised(
        HANDLE,
        Box::new(move |buffers, _, _| {
            *buffers = BufferStore::new();
            buffers.alloc(SCRATCH, 1);
            buffers.write(SCRATCH, 0, &[10])?;
            Ok(vec![])
        }),
    );
    assert!(matches!(
        dispatch(&executor, vec![], vec![declared]),
        ExecutorResponse::DispatchDone { job_id: JOB, .. }
    ));
    assert_buffer(&executor, declared, None);
    assert_buffer(&executor, unrelated, None);
    assert_buffer(&executor, SCRATCH, Some(&[10]));
}

#[test]
fn panic_payload_drop_does_not_unwind_out_of_the_executor() {
    struct PanicsOnDrop;
    impl Drop for PanicsOnDrop {
        fn drop(&mut self) {
            panic!("panic during payload drop");
        }
    }

    let executor = CpuExecutor::new();
    let output = seeded(&executor, &[7]);
    executor.install_specialised(
        HANDLE,
        Box::new(|buffers, _, outputs| {
            buffers.write(outputs[0], 0, &[55])?;
            panic_any(PanicsOnDrop);
        }),
    );
    let response = catch_unwind(AssertUnwindSafe(|| {
        dispatch(&executor, vec![], vec![output])
    }))
    .expect("panic payload cleanup escaped the executor");
    assert_runtime_error(response, "unknown panic payload");
    assert_buffer(&executor, output, Some(&[7]));
    assert!(matches!(
        executor.handle(ExecutorRequest::Heartbeat),
        ExecutorResponse::Alive { .. }
    ));
}

#[test]
fn recursive_panic_payload_drop_stops_after_the_first_cleanup_unwind() {
    struct Primary;
    impl Drop for Primary {
        fn drop(&mut self) {
            panic_any(Secondary);
        }
    }
    struct Secondary;
    impl Drop for Secondary {
        fn drop(&mut self) {
            panic!("secondary payload must never be dropped");
        }
    }
    let executor = CpuExecutor::new();
    executor.install_specialised(HANDLE, Box::new(|_, _, _| panic_any(Primary)));
    assert_runtime_error(dispatch(&executor, vec![], vec![]), "unknown panic payload");
    assert!(matches!(
        executor.handle(ExecutorRequest::Heartbeat),
        ExecutorResponse::Alive { .. }
    ));
}

#[derive(Clone, Copy)]
enum Mutation {
    Borrow(usize),
    Write(usize),
    Allocate(usize, usize),
    Free(usize),
    Replace,
}

#[test]
fn bounded_mutation_sequences_match_copy_oracle() {
    let operations = [
        Mutation::Borrow(0),
        Mutation::Write(1),
        Mutation::Allocate(2, 2),
        Mutation::Allocate(0, 0),
        Mutation::Free(0),
        Mutation::Replace,
    ];
    let combinations = operations.len().pow(3);
    for seed in 0..combinations {
        let mut encoded = seed;
        let sequence = std::array::from_fn::<_, 3, _>(|_| {
            let operation = operations[encoded % operations.len()];
            encoded /= operations.len();
            operation
        });
        let original = [Some(vec![1, 2]), Some(vec![3]), None];
        let mut expected = original.clone();
        for operation in sequence {
            match operation {
                Mutation::Borrow(slot) | Mutation::Write(slot) => {
                    if let Some(byte) = expected[slot].as_mut().and_then(|bytes| bytes.first_mut())
                    {
                        *byte = 40;
                    }
                }
                Mutation::Allocate(slot, size) => expected[slot] = Some(vec![0; size]),
                Mutation::Free(slot) => expected[slot] = None,
                Mutation::Replace => expected = [None, None, None],
            }
        }

        for fail in [false, true] {
            let executor = CpuExecutor::new();
            let ids = [seeded(&executor, &[1, 2]), seeded(&executor, &[3]), SCRATCH];
            executor.install_specialised(
                HANDLE,
                Box::new(move |buffers, _, _| {
                    for operation in sequence {
                        match operation {
                            Mutation::Borrow(slot) => {
                                if let Ok(bytes) = buffers.get_mut(ids[slot]) {
                                    if let Some(first) = bytes.first_mut() {
                                        *first = 40;
                                    }
                                }
                            }
                            Mutation::Write(slot) => {
                                let _ = buffers.write(ids[slot], 0, &[40]);
                            }
                            Mutation::Allocate(slot, size) => buffers.alloc(ids[slot], size),
                            Mutation::Free(slot) => buffers.free(ids[slot]),
                            Mutation::Replace => *buffers = BufferStore::new(),
                        }
                    }
                    if fail {
                        Err("injected sequence error".into())
                    } else {
                        Ok(vec![])
                    }
                }),
            );
            let response = dispatch(&executor, vec![ids[0]], vec![ids[1]]);
            if fail {
                assert_runtime_error(response, "injected sequence error");
            } else {
                assert!(matches!(
                    response,
                    ExecutorResponse::DispatchDone { job_id: JOB, .. }
                ));
            }
            let oracle = if fail { &original } else { &expected };
            for (&buffer, bytes) in ids.iter().zip(oracle) {
                assert_buffer(&executor, buffer, bytes.as_deref());
            }
        }
    }
}
