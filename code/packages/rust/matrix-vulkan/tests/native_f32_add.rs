#![cfg(feature = "native-vulkan")]

use std::collections::BTreeMap;

use matrix_ir::{DType, Graph, GraphBuilder, Shape};
use matrix_vulkan::{
    native::{DeviceSelection, NativeF32AddDevice, VulkanEntry},
    AddDriver, DriverError, F32AddDriver, F32AddExecutor, F32AddPlan, F32MulPlan, FenceState,
    I32AddPlan, MulDriver, Readback,
};

mod support;

fn selected() -> NativeF32AddDevice {
    let path = std::env::var_os("MATRIX_VULKAN_TEST_LIBRARY").expect("trusted Vulkan library path");
    assert!(std::path::Path::new(&path).is_absolute());
    let selection = DeviceSelection {
        device_index: std::env::var("MATRIX_VULKAN_TEST_DEVICE")
            .unwrap()
            .parse()
            .unwrap(),
        queue_family_index: std::env::var("MATRIX_VULKAN_TEST_QUEUE")
            .unwrap()
            .parse()
            .unwrap(),
        allow_cpu: std::env::var("MATRIX_VULKAN_TEST_ALLOW_CPU").as_deref() == Ok("1"),
    };
    unsafe { NativeF32AddDevice::from_entry(VulkanEntry::load_from(path).unwrap(), selection) }
        .unwrap()
}

fn graph(words: u32, dtype: DType, multiply: bool) -> Graph {
    let mut builder = GraphBuilder::new();
    let shape = Shape::from(&[words]);
    let lhs = builder.input(dtype, shape.clone());
    let rhs = builder.input(dtype, shape);
    let output = if multiply {
        builder.mul(&lhs, &rhs)
    } else {
        builder.add(&lhs, &rhs)
    };
    builder.output(&output);
    builder.build().unwrap()
}

fn add(
    executor: &mut F32AddExecutor<NativeF32AddDevice>,
    words: u32,
    inputs: [&[u8]; 2],
) -> Vec<u8> {
    let plan = F32AddPlan::from_graph(&graph(words, DType::F32, false)).unwrap();
    executor.submit(plan, inputs).unwrap();
    let Readback::Complete(output) = executor.wait(10_000_000_000).unwrap() else {
        panic!("selected device did not complete F32 Add");
    };
    output
}

fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

#[test]
#[ignore = "requires an explicitly selected native Vulkan device"]
fn selected_device_runs_named_f32_add_and_shares_the_slot_among_three_kernels() {
    let mut device = selected();
    let i32_add = I32AddPlan::from_graph(&graph(1, DType::I32, false)).unwrap();
    let f32_mul = F32MulPlan::from_graph(&graph(1, DType::F32, true)).unwrap();
    let f32_add = F32AddPlan::from_graph(&graph(1, DType::F32, false)).unwrap();
    let operands: [&[u8]; 2] = [&1.5f32.to_le_bytes(), &2f32.to_le_bytes()];

    // Prepared Mul ownership blocks both Adds on the same device.
    let mul = device.prepare_mul(f32_mul, operands).unwrap();
    assert!(matches!(
        device.prepare(i32_add, operands),
        Err(DriverError::Busy)
    ));
    assert!(matches!(
        device.prepare_f32_add(f32_add, operands),
        Err(DriverError::Busy)
    ));
    drop(mul);

    let mut add_command = device.prepare_f32_add(f32_add, operands).unwrap();
    device.submit(&mut add_command).unwrap();
    assert!(matches!(
        device.prepare_mul(f32_mul, operands),
        Err(DriverError::Busy)
    ));
    assert_eq!(
        device.wait(&mut add_command, 10_000_000_000),
        Ok(FenceState::Complete)
    );
    assert!(matches!(
        device.prepare(i32_add, operands),
        Err(DriverError::Busy)
    ));
    let mut result = [0; 4];
    assert_eq!(device.readback(&mut add_command, &mut result), Ok(4));
    assert_eq!(result, 3.5f32.to_le_bytes());
    drop(add_command);

    let mut legacy = device
        .prepare(i32_add, [&i32::MAX.to_le_bytes(), &1i32.to_le_bytes()])
        .unwrap();
    device.submit(&mut legacy).unwrap();
    assert_eq!(
        device.wait(&mut legacy, 10_000_000_000),
        Ok(FenceState::Complete)
    );
    assert_eq!(device.readback(&mut legacy, &mut result), Ok(4));
    assert_eq!(result, i32::MIN.to_le_bytes());
    drop(legacy);

    let info = device.device_info().clone();
    let mut executor = F32AddExecutor::new(device);
    let inputs = BTreeMap::from([
        (
            "signal",
            bytes(&[
                0x3f800000, 0x3f800000, 0xbf800000, 0x3f800000, 0x00800000, 0x80800000, 0x7f7fffff,
                0xff800000, 0xff800001, 0x80000000, 0x007fffff, 1,
            ]),
        ),
        (
            "offset",
            bytes(&[
                0x33800000, 0x33800001, 0xb3800000, 0xb3000001, 0x807fffff, 0x007fffff, 0x73000000,
                0x7f800000, 0x3f800000, 0x80000000, 1, 0x80000001,
            ]),
        ),
    ]);
    let shifted = add(&mut executor, 12, [&inputs["signal"], &inputs["offset"]]);
    let outputs = BTreeMap::from([("shifted_signal", shifted)]);
    assert_eq!(
        outputs["shifted_signal"],
        bytes(&[
            0x3f800000, 0x3f800001, 0xbf800000, 0x3f7fffff, 1, 0x80000001, 0x7f800000, 0x7fc00000,
            0x7fc00000, 0x80000000, 0x00800000, 0,
        ])
    );
    println!("Vulkan {info:?}: signal + offset → shifted_signal, 12 bit-exact words");
    if let Some(source) = std::env::var_os("MATRIX_VULKAN_F32_ADD_TEST_CORPUS") {
        support::replay_corpus(
            &source,
            "MATRIX_VULKAN_F32_ADD_TEST_EXPECTED",
            "MATRIX_VULKAN_F32_ADD_TEST_OBSERVED",
            |words, inputs| add(&mut executor, words, inputs),
        );
    }
}
