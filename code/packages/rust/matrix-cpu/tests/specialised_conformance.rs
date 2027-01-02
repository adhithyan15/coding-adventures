//! Exercise installed CPU specialisations through executor requests.

use compute_ir::BufferId;
use executor_protocol::{ErrorCode, ExecutorRequest, ExecutorResponse};
use matrix_cpu::{build_specialised_kernel, specialiser, CpuExecutor};
use matrix_ir::DType;
use matrix_profile::{RangeClass, ShapeClass, SpecKey};

fn float_bytes(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn constant_key(op_kind: u8, slot: u8, values: &[f32]) -> SpecKey {
    SpecKey {
        op_kind,
        dtype: DType::F32,
        shape_class: ShapeClass::Dynamic,
        range_class: RangeClass::Constant {
            bytes: float_bytes(values),
        },
        backend_id: 0,
        folded_slot: Some(slot),
    }
}

struct Kernel {
    executor: CpuExecutor,
    handle: u64,
}

impl Kernel {
    fn new(key: SpecKey) -> Self {
        let executor = CpuExecutor::new();
        let handle = specialiser().specialise(&key).unwrap().handle;
        executor.install_specialised(handle, build_specialised_kernel(&key, handle).unwrap());
        Self { executor, handle }
    }

    fn upload(&self, data: &[u8]) -> BufferId {
        let ExecutorResponse::BufferAllocated { buffer } =
            self.executor.handle(ExecutorRequest::AllocBuffer {
                bytes: data.len() as u64,
            })
        else {
            panic!("allocation refused for {} bytes", data.len());
        };
        assert!(matches!(
            self.executor.handle(ExecutorRequest::UploadBuffer { buffer, offset: 0, data: data.to_vec() }),
            ExecutorResponse::BufferUploaded { buffer: acknowledged } if acknowledged == buffer
        ));
        buffer
    }

    fn dispatch(&self, inputs: &[BufferId], outputs: &[BufferId]) -> ExecutorResponse {
        self.executor.handle(ExecutorRequest::DispatchSpecialised {
            job_id: 42,
            handle: self.handle,
            inputs: inputs.to_vec(),
            outputs: outputs.to_vec(),
        })
    }

    fn assert_output(&self, buffer: BufferId, expected: &[u8]) {
        match self.executor.handle(ExecutorRequest::DownloadBuffer {
            buffer,
            offset: 0,
            len: expected.len() as u64,
        }) {
            ExecutorResponse::BufferData {
                buffer: actual,
                data,
            } => {
                assert_eq!(actual, buffer);
                assert_eq!(data, expected);
            }
            other => panic!("output read failed: {other:?}"),
        }
    }
}

fn assert_done(reply: ExecutorResponse) {
    assert!(
        matches!(reply, ExecutorResponse::DispatchDone { job_id: 42, timings } if timings.len() == 1)
    );
}

fn assert_refused(reply: ExecutorResponse, expected: &str) {
    match reply {
        ExecutorResponse::Error {
            code,
            job_id,
            message,
        } => {
            assert_eq!(code, ErrorCode::RUNTIME_ERROR);
            assert_eq!(job_id, Some(42));
            assert!(message.contains(expected), "{message:?}");
        }
        other => panic!("specialised call was not refused: {other:?}"),
    }
}

#[test]
fn folded_binary_dispatch_preserves_operand_order() {
    let cases = [
        (0x07, [4.0, 6.0, 10.0], [4.0, 6.0, 10.0]),    // Add
        (0x08, [0.0, -2.0, -6.0], [0.0, 2.0, 6.0]),    // Sub
        (0x09, [4.0, 8.0, 16.0], [4.0, 8.0, 16.0]),    // Mul
        (0x0a, [1.0, 0.5, 0.25], [1.0, 2.0, 4.0]),     // Div
        (0x0b, [2.0, 4.0, 8.0], [2.0, 4.0, 8.0]),      // Max
        (0x0c, [2.0, 2.0, 2.0], [2.0, 2.0, 2.0]),      // Min
        (0x0d, [4.0, 16.0, 256.0], [4.0, 16.0, 64.0]), // Pow
    ];
    for (kind, folded_left, folded_right) in cases {
        for (slot, expected) in [(0, folded_left), (1, folded_right)] {
            let kernel = Kernel::new(constant_key(kind, slot, &[2.0]));
            let input = kernel.upload(&float_bytes(&[2.0, 4.0, 8.0]));
            let output = kernel.upload(&[0xa5; 12]);
            assert_done(kernel.dispatch(&[input], &[output]));
            kernel.assert_output(output, &float_bytes(&expected));
        }
    }
    let kernel = Kernel::new(constant_key(0x07, 1, &[2.0]));
    let input = kernel.upload(&float_bytes(&[2.0, 4.0, 8.0]));
    let output = kernel.upload(&[0xa5; 12]);
    assert_refused(kernel.dispatch(&[], &[output]), "expects 1 input");
    assert_refused(kernel.dispatch(&[input], &[]), "expects 1 output");
    kernel.assert_output(output, &[0xa5; 12]);
}

#[test]
fn folded_unary_dispatch_fills_the_output_without_any_inputs() {
    let cases = [
        (0x00, 2.0, -2.0), // Neg
        (0x01, -3.0, 3.0), // Abs
        (0x02, 9.0, 3.0),  // Sqrt
        (0x03, 0.0, 1.0),  // Exp
        (0x04, 1.0, 0.0),  // Log
        (0x05, 0.0, 0.0),  // Tanh
        (0x06, 4.0, 0.25), // Recip
    ];
    for (kind, value, expected) in cases {
        let kernel = Kernel::new(constant_key(kind, 0, &[value]));
        let output = kernel.upload(&[0xa5; 20]);
        assert_done(kernel.dispatch(&[], &[output]));
        kernel.assert_output(output, &float_bytes(&[expected; 5]));
    }
    let kernel = Kernel::new(constant_key(0x06, 0, &[4.0]));
    let output = kernel.upload(&[0xa5; 20]);
    assert_refused(kernel.dispatch(&[output], &[output]), "expects 0 inputs");
    assert_refused(kernel.dispatch(&[], &[]), "expects 1 output");
    kernel.assert_output(output, &[0xa5; 20]);
}

#[test]
fn folded_matrix_dispatch_checks_row_extent_without_publishing_partial_bytes() {
    let kernel = Kernel::new(constant_key(0x15, 1, &[2.0, 1.0, -1.0, 3.0]));
    let input = kernel.upload(&float_bytes(&[1.0, 3.0, 2.0, -4.0]));
    let wrong_extent = kernel.upload(&float_bytes(&[1.0, 3.0, 2.0]));
    let output = kernel.upload(&[0xa5; 16]);
    assert_refused(kernel.dispatch(&[], &[output]), "expects 1 input");
    assert_refused(kernel.dispatch(&[input], &[]), "expects 1 output");
    assert_refused(
        kernel.dispatch(&[wrong_extent], &[output]),
        "not a multiple",
    );
    kernel.assert_output(output, &[0xa5; 16]);
    assert_done(kernel.dispatch(&[input], &[output]));
    kernel.assert_output(output, &float_bytes(&[-1.0, 10.0, 8.0, -10.0]));
}

#[test]
fn folded_four_column_matrix_uses_its_row_major_rhs() {
    let matrix = [
        0.0, 0.0, 2.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 3.0, 0.0, 0.0,
    ];
    let kernel = Kernel::new(constant_key(0x15, 1, &matrix));
    let input = kernel.upload(&float_bytes(&[
        1.0, 2.0, 3.0, 4.0, -2.0, 0.0, 7.0, -1.0, 5.0, -8.0, 0.0, 2.0,
    ]));
    let output = kernel.upload(&[0xa5; 48]);
    assert_done(kernel.dispatch(&[input], &[output]));
    kernel.assert_output(
        output,
        &float_bytes(&[
            2.0, 12.0, 2.0, -3.0, 0.0, -3.0, -4.0, -7.0, -8.0, 6.0, 10.0, 0.0,
        ]),
    );
}

#[test]
fn unsupported_specialisations_remain_uninstalled() {
    let mut wrong_dtype = constant_key(0x07, 1, &[2.0]);
    wrong_dtype.dtype = DType::F64;
    let mut unknown_range = constant_key(0x07, 1, &[2.0]);
    unknown_range.range_class = RangeClass::Unknown;
    let mut misaligned_matrix = constant_key(0x15, 1, &[2.0]);
    misaligned_matrix.range_class = RangeClass::Constant { bytes: vec![0; 15] };
    for key in [
        wrong_dtype,
        unknown_range,
        misaligned_matrix,
        constant_key(0x15, 0, &[1.0; 4]),
        constant_key(0x15, 1, &[1.0; 9]),
        constant_key(0x0d, 2, &[1.0]),
        constant_key(0x00, 1, &[1.0]),
        constant_key(0x07, 1, &[1.0; 2]),
    ] {
        assert!(build_specialised_kernel(&key, 0).is_none(), "{key:?}");
    }
}
