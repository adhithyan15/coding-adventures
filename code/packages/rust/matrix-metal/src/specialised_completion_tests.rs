use super::*;
use compute_ir::BufferId;
use matrix_ir::DType;
use matrix_profile::{RangeClass, ShapeClass, SpecKey};
use metal_compute::MetalCommandError;
use std::sync::atomic::{AtomicBool, Ordering};

fn native_executor() -> Option<MetalExecutor> {
    match MetalExecutor::new() {
        Ok(executor) => Some(executor),
        Err(error)
            if error == "MetalDevice::new: NoDevice"
                && std::env::var_os("NEURAL_VM_REQUIRE_METAL").is_none() =>
        {
            eprintln!("Metal device unavailable: {error}");
            None
        }
        Err(error) => panic!("Metal executor initialization failed: {error}"),
    }
}

fn words(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn reserve(executor: &MetalExecutor, contents: &[u8]) -> BufferId {
    let reply = executor.handle(ExecutorRequest::AllocBuffer {
        bytes: contents.len() as u64,
    });
    let ExecutorResponse::BufferAllocated { buffer } = reply else {
        panic!("allocation failed: {reply:?}");
    };
    let uploaded = executor.handle(ExecutorRequest::UploadBuffer {
        buffer,
        offset: 0,
        data: contents.to_vec(),
    });
    assert!(matches!(uploaded, ExecutorResponse::BufferUploaded { .. }));
    buffer
}

fn read(executor: &MetalExecutor, buffer: BufferId, len: usize) -> Vec<u8> {
    let reply = executor.handle(ExecutorRequest::DownloadBuffer {
        buffer,
        offset: 0,
        len: len as u64,
    });
    let ExecutorResponse::BufferData {
        buffer: returned,
        data,
    } = reply
    else {
        panic!("readback failed: {reply:?}");
    };
    assert_eq!(returned, buffer);
    assert_eq!(data.len(), len);
    data
}

fn emitted(op_kind: u8, folded_slot: u8, handle: u64) -> EmittedKernel {
    emit_specialised_kernel(
        &SpecKey {
            op_kind,
            dtype: DType::F32,
            shape_class: ShapeClass::Dynamic,
            range_class: RangeClass::Constant {
                bytes: 2.0_f32.to_le_bytes().to_vec(),
            },
            backend_id: 1,
            folded_slot: Some(folded_slot),
        },
        handle,
    )
    .expect("fixture must have a Metal specialisation")
}

#[test]
fn generated_specialisations_acknowledge_only_success_and_retry_on_metal() {
    let Some(executor) = native_executor() else {
        return;
    };
    let input = words(&[0.5, -1.0, 8.0]);
    let input_buffer = reserve(&executor, &input);
    let canary = words(&[101.0, 102.0, 103.0]);

    for (op_kind, folded_slot, inputs, expected) in [
        (0x00, 0, vec![], words(&[-2.0; 3])),
        (0x07, 1, vec![input_buffer], words(&[2.5, 1.0, 10.0])),
    ] {
        let handle = 0x200 + u64::from(op_kind);
        let generated = emitted(op_kind, folded_slot, handle);
        assert_eq!(generated.input_buffer_count, inputs.len());
        let refuse_once = AtomicBool::new(true);
        executor
            .install_emitted_with_finish(handle, generated, move |batch| {
                if refuse_once.swap(false, Ordering::Relaxed) {
                    // Model the error returned by finish. Dropping the recording
                    // here keeps this a fault at the reply boundary, not a GPU fault.
                    drop(batch);
                    Err(MetalCommandError::CompletionStatus(5))
                } else {
                    batch.finish()
                }
            })
            .unwrap();

        let output = reserve(&executor, &canary);
        let dispatch = |job_id| {
            executor.handle(ExecutorRequest::DispatchSpecialised {
                job_id,
                handle,
                inputs: inputs.clone(),
                outputs: vec![output],
            })
        };
        let reply = dispatch(17);
        assert!(
            matches!(
                reply,
                ExecutorResponse::Error {
                    code: ErrorCode::RUNTIME_ERROR,
                    job_id: Some(17),
                    ref message,
                } if message.contains("stopped with status 5")
            ),
            "{reply:?}"
        );
        assert_eq!(read(&executor, output, canary.len()), canary);
        assert_eq!(read(&executor, input_buffer, input.len()), input);

        let reply = dispatch(18);
        assert!(
            matches!(
                reply,
                ExecutorResponse::DispatchDone { job_id: 18, ref timings }
                    if timings.len() == 1 && timings[0].op_index == 0
            ),
            "{reply:?}"
        );
        assert_eq!(read(&executor, output, expected.len()), expected);

        // Exercise the public installer too, with its real always-checked finish.
        executor
            .install_specialised_from_emitted(handle, emitted(op_kind, folded_slot, handle))
            .unwrap();
        let reply = dispatch(19);
        assert!(
            matches!(reply, ExecutorResponse::DispatchDone { job_id: 19, .. }),
            "{reply:?}"
        );
        assert_eq!(read(&executor, output, expected.len()), expected);
    }
}

#[test]
fn generated_zero_elements_skip_completion() {
    let Some(executor) = native_executor() else {
        return;
    };
    let handle = 0x300;
    executor
        .install_emitted_with_finish(handle, emitted(0x00, 0, handle), |_| {
            panic!("a zero-element dispatch must never submit a command");
        })
        .unwrap();

    // Parent Metal allocation requires nonempty storage, while F32 element
    // count is derived from complete words. A one-byte reservation has no words.
    let canary = [0xa5];
    let output = reserve(&executor, &canary);
    let reply = executor.handle(ExecutorRequest::DispatchSpecialised {
        job_id: 20,
        handle,
        inputs: vec![],
        outputs: vec![output],
    });
    assert!(
        matches!(
            reply,
            ExecutorResponse::DispatchDone { job_id: 20, ref timings } if timings.is_empty()
        ),
        "{reply:?}"
    );
    assert_eq!(read(&executor, output, canary.len()), canary);
}
