use std::ptr;

use matrix_ir::{DType, GraphBuilder, Shape, TensorId};
use matrix_ir_json::{
    decode_inference_manifest, encode_inference_manifest, InferenceBindingError, InferenceManifest,
};

fn example() -> InferenceManifest {
    let mut build = GraphBuilder::new();
    let value = build.input(DType::F32, Shape::from(&[2]));
    let other = build.input(DType::I32, Shape::from(&[1]));
    let empty = build.input(DType::U8, Shape::from(&[0]));
    for tensor in [&value, &other, &value, &empty] {
        build.output(tensor);
    }
    InferenceManifest::new(
        build.build().unwrap(),
        ["value", "VALUE", "empty"].map(str::to_owned).into(),
        ["value", "other", "again", "empty"]
            .map(str::to_owned)
            .into(),
    )
    .unwrap()
}

#[test]
fn named_inputs_borrow_payloads_and_follow_graph_order() {
    let input = [0xfa; 8];
    let other = [0x9c; 4];
    let slices = {
        let manifest = example();
        let temporary_name = "value".to_owned();
        manifest
            .bind_inputs(&[("VALUE", &other), ("empty", &[]), (&temporary_name, &input)])
            .unwrap()
    };
    assert!(ptr::eq(slices[0], input.as_slice()));
    assert!(ptr::eq(slices[1], other.as_slice()));
    assert!(slices[2].is_empty());
}

#[test]
fn names_and_input_extents_fail_at_typed_positions() {
    use InferenceBindingError::{DuplicateInput, InputLength, MissingInput, UnknownInput};
    let manifest = example();
    assert_eq!(
        manifest.bind_inputs(&[("value", &[0; 8]), ("Value", &[1; 4])]),
        Err(UnknownInput { supplied_index: 1 })
    );
    assert_eq!(
        manifest.bind_inputs(&[("VALUE", &[0; 4]), ("VALUE", &[1; 4])]),
        Err(DuplicateInput {
            supplied_index: 1,
            input_index: 1
        })
    );
    assert_eq!(
        manifest.bind_inputs(&[("empty", &[]), ("VALUE", &[1; 4])]),
        Err(MissingInput { input_index: 0 })
    );
    assert_eq!(
        manifest.bind_inputs(&[("value", &[0; 7])]),
        Err(InputLength {
            input_index: 0,
            expected: 8,
            actual: 7
        })
    );
    assert_eq!(
        manifest.bind_inputs(&[("empty", &[0])]),
        Err(InputLength {
            input_index: 2,
            expected: 0,
            actual: 1
        })
    );
    assert_eq!(
        manifest.bind_inputs(&[("VALUE", &[0; 5])]),
        Err(InputLength {
            input_index: 1,
            expected: 4,
            actual: 5
        })
    );
}

#[test]
fn named_outputs_preserve_tensor_aliases_and_exact_borrowed_positions() {
    let manifest = example();
    let canonical = encode_inference_manifest(&manifest).unwrap();
    let manifest = decode_inference_manifest(&canonical).unwrap();
    let value = vec![0xa1; 8];
    let other = vec![0xb2; 4];
    let alias = vec![0xc3; 8];
    let outputs = [value.as_slice(), other.as_slice(), alias.as_slice(), &[]];
    let named = manifest.bind_outputs(&outputs).unwrap();

    assert_eq!(
        named.iter().map(|v| v.binding.name).collect::<Vec<_>>(),
        ["value", "other", "again", "empty"]
    );
    assert_eq!(named[0].binding.tensor.id, TensorId(0));
    assert!(ptr::eq(named[0].binding.tensor, named[2].binding.tensor));
    assert_eq!(named[1].binding.tensor.dtype, DType::I32);
    for (value, output) in named.iter().zip(outputs) {
        assert!(ptr::eq(value.bytes, output));
        assert_eq!(value.binding.byte_len, output.len() as u64);
    }
    assert_eq!(encode_inference_manifest(&manifest).unwrap(), canonical);
}

#[test]
fn output_validation_refuses_bad_count_or_any_extent() {
    use InferenceBindingError::{OutputCount, OutputLength};
    let manifest = example();
    let valid = vec![vec![0; 8], vec![1; 4], vec![2; 8], Vec::new()];
    assert_eq!(
        manifest.bind_outputs(&valid[..3]),
        Err(OutputCount {
            expected: 4,
            actual: 3
        })
    );
    let mut too_many = valid.clone();
    too_many.push(Vec::new());
    assert_eq!(
        manifest.bind_outputs(&too_many),
        Err(OutputCount {
            expected: 4,
            actual: 5
        })
    );
    for (output_index, extents) in [(0, &[7, 9][..]), (2, &[7, 9]), (3, &[1])] {
        for &actual in extents {
            let mut malformed = valid.clone();
            malformed[output_index].resize(actual, 1);
            assert_eq!(
                manifest.bind_outputs(&malformed),
                Err(OutputLength {
                    output_index,
                    expected: valid[output_index].len() as u64,
                    actual,
                })
            );
        }
    }
    assert_eq!(manifest.bind_outputs(&valid).unwrap().len(), 4);
}

#[test]
fn a_zero_input_manifest_still_requires_valid_named_outputs() {
    let mut build = GraphBuilder::new();
    let literal = build.constant(DType::U8, Shape::from(&[1]), vec![27]);
    build.output(&literal);
    let manifest =
        InferenceManifest::new(build.build().unwrap(), Vec::new(), vec!["answer".into()]).unwrap();
    assert!(manifest.bind_inputs(&[]).unwrap().is_empty());
    assert_eq!(
        manifest.bind_inputs(&[("unexpected", &[])]),
        Err(InferenceBindingError::UnknownInput { supplied_index: 0 })
    );
    let reply = [vec![27]];
    let named = manifest.bind_outputs(&reply).unwrap();
    assert_eq!(named[0].binding.name, "answer");
    assert!(ptr::eq(named[0].bytes, reply[0].as_slice()));
}

#[test]
fn generated_orders_match_input_identity_through_the_full_binding_limit() {
    let mut rng = 0x71c3_1dbc_u32;
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 17;
        rng ^= rng << 5;
        rng as usize
    };
    for count in [1, 2, 9, 31, 128, 256] {
        let names: Vec<_> = (0..count).map(|i| format!("field-{i:03}")).collect();
        let mut build = GraphBuilder::new();
        let inputs: Vec<_> = (0..count)
            .map(|i| build.input(DType::U8, Shape::from(&[(i % 21) as u32])))
            .collect();
        build.output(&inputs[0]);
        let manifest =
            InferenceManifest::new(build.build().unwrap(), names.clone(), vec!["first".into()])
                .unwrap();
        let data: Vec<_> = (0..count).map(|i| vec![i as u8; i % 21]).collect();
        let mut shuffled: Vec<_> = (0..count).collect();
        for _ in 0..32 {
            for i in (1..count).rev() {
                shuffled.swap(i, next() % (i + 1));
            }
            let provided: Vec<_> = shuffled
                .iter()
                .map(|&i| (names[i].as_str(), data[i].as_slice()))
                .collect();
            let arrived = manifest.bind_inputs(&provided).unwrap();
            assert!(arrived
                .iter()
                .zip(&data)
                .all(|(&arrived, expected)| ptr::eq(arrived, expected.as_slice())));
            let removed = shuffled[count - 1];
            assert_eq!(
                manifest.bind_inputs(&provided[..count - 1]),
                Err(InferenceBindingError::MissingInput {
                    input_index: removed
                })
            );
        }
    }
}
