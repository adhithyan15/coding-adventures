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

fn check_generated_finish(
    executor: &MetalExecutor,
    op_kind: u8,
    folded_slot: u8,
    inputs: &[BufferId],
    expected: &[f32],
) {
    let handle = 0x200 + u64::from(op_kind);
    let generated = emitted(op_kind, folded_slot, handle);
    assert_eq!(generated.input_buffer_count, inputs.len());
    let refuse_once = AtomicBool::new(true);
    executor
        .install_emitted_with_finish(handle, generated, move |batch| {
            if refuse_once.swap(false, Ordering::Relaxed) {
                // Model the finish error without submitting a doomed command.
                drop(batch);
                Err(MetalCommandError::CompletionStatus(5))
            } else {
                batch.finish()
            }
        })
        .unwrap();

    let canary = words(&[101.0, 102.0, 103.0]);
    let output = reserve(executor, &canary);
    let dispatch = |job_id, buffer| {
        executor.handle(ExecutorRequest::DispatchSpecialised {
            job_id,
            handle,
            inputs: inputs.to_vec(),
            outputs: vec![buffer],
        })
    };
    let reply = dispatch(17, output);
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
    assert_eq!(read(executor, output, canary.len()), canary);

    let expected = words(expected);
    let reply = dispatch(18, output);
    assert!(
        matches!(
            reply,
            ExecutorResponse::DispatchDone { job_id: 18, ref timings }
                if timings.len() == 1 && timings[0].op_index == 0
        ),
        "{reply:?}"
    );
    assert_eq!(read(executor, output, expected.len()), expected);

    // Also use the public installer and a fresh canary, without injection.
    executor
        .install_specialised_from_emitted(handle, emitted(op_kind, folded_slot, handle))
        .unwrap();
    let fresh_output = reserve(executor, &canary);
    let reply = dispatch(19, fresh_output);
    assert!(
        matches!(reply, ExecutorResponse::DispatchDone { job_id: 19, .. }),
        "{reply:?}"
    );
    assert_eq!(read(executor, fresh_output, expected.len()), expected);
}

#[test]
fn generated_fill_refuses_failed_completion_and_retries_on_metal() {
    if let Some(executor) = native_executor() {
        check_generated_finish(&executor, 0x00, 0, &[], &[-2.0; 3]);
    }
}

#[test]
fn generated_folded_add_refuses_failed_completion_and_retries_on_metal() {
    if let Some(executor) = native_executor() {
        let input = words(&[0.5, -1.0, 8.0]);
        let buffer = reserve(&executor, &input);
        check_generated_finish(&executor, 0x07, 1, &[buffer], &[2.5, 1.0, 10.0]);
        assert_eq!(read(&executor, buffer, input.len()), input);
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
