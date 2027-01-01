use compute_ir::{
    BufferId, ComputeGraph, ExecutorId, PlacedTensor, Residency, TensorByteLimitError,
    WIRE_FORMAT_VERSION,
};
use matrix_ir::{DType, Shape, TensorId};

const CAP: u64 = 16 * 1024 * 1024;
const EX: ExecutorId = ExecutorId(3);

fn packet(descriptors: &[(DType, &[u32])]) -> ComputeGraph {
    let tensors = descriptors
        .iter()
        .enumerate()
        .map(|(position, &(dtype, dims))| PlacedTensor {
            id: TensorId(u32::try_from(position).unwrap()),
            dtype,
            shape: Shape::from(dims),
            residency: Residency {
                executor: EX,
                buffer: BufferId(position as u64),
            },
        })
        .collect();
    ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: vec![],
        outputs: vec![],
        constants: vec![],
        ops: vec![],
        tensors,
    }
}

fn exceeded(tensor: u32, required_bytes: u64, max_bytes: u64) -> TensorByteLimitError {
    TensorByteLimitError::LimitExceeded {
        tensor: TensorId(tensor),
        required_bytes,
        max_bytes,
    }
}

#[test]
fn inclusive_limit_checks_bytes_across_dtypes() {
    let exact = packet(&[(DType::F32, &[2048, 2048]), (DType::F64, &[1024, 2048])]);
    assert_eq!(exact.check_tensor_byte_limit(CAP), Ok(()));
    assert_eq!(
        exact.check_tensor_byte_limit(CAP - 1),
        Err(exceeded(0, CAP, CAP - 1))
    );
    let one_byte_over = packet(&[(DType::U8, &[16_777_217])]);
    assert_eq!(
        one_byte_over.check_tensor_byte_limit(CAP),
        Err(exceeded(0, CAP + 1, CAP))
    );
    let one_dimension_over = packet(&[(DType::F32, &[2049, 2048])]);
    assert_eq!(
        one_dimension_over.check_tensor_byte_limit(CAP),
        Err(exceeded(0, 16_785_408, CAP))
    );
}

#[test]
fn table_order_decides_between_extent_and_arithmetic_failures() {
    let over = (DType::I32, &[5][..]);
    let overflow = (DType::F32, &[u32::MAX, u32::MAX][..]);
    let fits = (DType::U8, &[1][..]);
    let extent_first = packet(&[fits, over, overflow]);
    assert_eq!(
        extent_first.check_tensor_byte_limit(19),
        Err(exceeded(1, 20, 19))
    );
    let overflow_first = packet(&[fits, overflow, over]);
    assert_eq!(
        overflow_first.check_tensor_byte_limit(19),
        Err(TensorByteLimitError::Overflow {
            tensor: TensorId(1)
        })
    );
}

#[test]
fn scalar_empty_and_zero_dimensions_keep_shape_arithmetic() {
    assert_eq!(packet(&[]).check_tensor_byte_limit(0), Ok(()));
    let early_zero = packet(&[(DType::F64, &[0, u32::MAX, u32::MAX, 2])]);
    assert_eq!(early_zero.check_tensor_byte_limit(0), Ok(()));
    let late_but_representable_zero = packet(&[(DType::F64, &[u32::MAX, u32::MAX, 0])]);
    assert_eq!(
        late_but_representable_zero.check_tensor_byte_limit(0),
        Ok(())
    );
    let late_zero = packet(&[(DType::U8, &[u32::MAX, u32::MAX, 2, 0])]);
    assert_eq!(
        late_zero.check_tensor_byte_limit(u64::MAX),
        Err(TensorByteLimitError::Overflow {
            tensor: TensorId(0)
        })
    );
    let scalar = packet(&[(DType::F64, &[])]);
    assert_eq!(scalar.check_tensor_byte_limit(8), Ok(()));
    assert_eq!(scalar.check_tensor_byte_limit(0), Err(exceeded(0, 8, 0)));
}

#[test]
fn maximum_u64_is_representable_at_one_byte_per_element() {
    // (2^32 - 1) * 641 * 6700417 = (2^32 - 1) * (2^32 + 1).
    let dims = &[u32::MAX, 641, 6_700_417];
    let u8_tensor = packet(&[(DType::U8, dims)]);
    assert_eq!(u8_tensor.check_tensor_byte_limit(u64::MAX), Ok(()));
    assert_eq!(
        u8_tensor.check_tensor_byte_limit(u64::MAX - 1),
        Err(exceeded(0, u64::MAX, u64::MAX - 1))
    );
    let f32_tensor = packet(&[(DType::F32, dims)]);
    assert_eq!(
        f32_tensor.check_tensor_byte_limit(u64::MAX),
        Err(TensorByteLimitError::Overflow {
            tensor: TensorId(0)
        })
    );
}

#[test]
fn an_unreferenced_table_row_is_checked_even_after_wire_round_trip() {
    let graph = packet(&[(DType::U8, &[7]), (DType::I32, &[9])]);
    assert!(graph.ops.is_empty() && graph.inputs.is_empty() && graph.outputs.is_empty());
    graph.validate().unwrap();
    let bytes = graph.to_bytes();
    let decoded = ComputeGraph::from_bytes(&bytes).unwrap();
    assert_eq!(
        decoded.check_tensor_byte_limit(35),
        Err(exceeded(1, 36, 35))
    );
    assert_eq!(graph.check_tensor_byte_limit(36), Ok(()));
    assert_eq!(decoded.to_bytes(), bytes);
    assert_eq!(graph, decoded);
}

#[test]
fn per_tensor_acceptance_is_independent_of_the_live_footprint() {
    let mut graph = packet(&[(DType::F32, &[2048, 2048]), (DType::F32, &[2048, 2048])]);
    graph.inputs = graph.tensors.clone();
    let score = graph.placement_score().unwrap();
    assert_eq!(score.executors[&EX].ingress_bytes, 2 * CAP);
    assert_eq!(graph.check_tensor_byte_limit(CAP), Ok(()));
}

#[test]
fn this_check_only_reads_the_actual_tensor_table() {
    let mut graph = packet(&[(DType::U8, &[1])]);
    graph.inputs = packet(&[(DType::U8, &[20])]).tensors;
    graph.format_version = 99;
    assert!(graph.validate().is_err());
    assert_eq!(graph.check_tensor_byte_limit(1), Ok(()));
    graph.tensors[0].id = TensorId(27);
    assert_eq!(graph.check_tensor_byte_limit(0), Err(exceeded(27, 1, 0)));
}
