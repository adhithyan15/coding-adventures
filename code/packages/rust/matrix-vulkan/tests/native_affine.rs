#![cfg(feature = "native-vulkan")]

use std::collections::BTreeMap;

use matrix_ir::{DType, Graph, GraphBuilder, Shape};
use matrix_vulkan::{
    native::{DeviceSelection, NativeF32AddDevice, VulkanEntry},
    AddDriver, DriverError, F32AddDriver, F32AddPlan, F32AffineDriver, F32AffineExecutor,
    F32AffinePlan, FenceState, Readback,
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

fn graph(words: u32, affine: bool) -> Graph {
    let mut builder = GraphBuilder::new();
    let shape = Shape::from(&[words]);
    let sample = builder.input(DType::F32, shape.clone());
    let coefficient = builder.input(DType::F32, shape.clone());
    let prediction = if affine {
        let intercept = builder.input(DType::F32, shape);
        let scaled = builder.mul(&sample, &coefficient);
        builder.add(&scaled, &intercept)
    } else {
        builder.add(&sample, &coefficient)
    };
    builder.output(&prediction);
    builder.build().unwrap()
}

fn affine(
    executor: &mut F32AffineExecutor<NativeF32AddDevice>,
    words: u32,
    inputs: [&[u8]; 3],
) -> Vec<u8> {
    let plan = F32AffinePlan::from_graph(&graph(words, true)).unwrap();
    executor.submit(plan, inputs).unwrap();
    let Readback::Complete(output) = executor.wait(10_000_000_000).unwrap() else {
        panic!("selected device did not complete F32 affine");
    };
    output
}

fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

#[test]
#[ignore = "requires an explicitly selected Vulkan device"]
fn selected_device_runs_named_affine_in_one_command_and_recovers_after_pending_drop() {
    let mut device = selected();
    let single = F32AddPlan::from_graph(&graph(1, false)).unwrap();
    let plan = F32AffinePlan::from_graph(&graph(1, true)).unwrap();
    let inputs: [&[u8]; 3] = [
        &2f32.to_le_bytes(),
        &3f32.to_le_bytes(),
        &(-6f32).to_le_bytes(),
    ];
    let mut pending = device.prepare_affine(plan, inputs).unwrap();
    assert!(matches!(
        device.prepare_f32_add(single, [&[0; 4], &[0; 4]]),
        Err(DriverError::Busy)
    ));
    device.submit(&mut pending).unwrap();
    let mut observed = [0xA5; 4];
    assert!(device.readback(&mut pending, &mut observed).is_err());
    assert_eq!(observed, [0xA5; 4]);
    drop(pending);

    let mut retry = device.prepare_affine(plan, inputs).unwrap();
    device.submit(&mut retry).unwrap();
    assert_eq!(
        device.wait(&mut retry, 10_000_000_000),
        Ok(FenceState::Complete)
    );
    assert!(device.readback(&mut retry, &mut observed[..3]).is_err());
    assert_eq!(observed, [0xA5; 4]);
    assert_eq!(device.readback(&mut retry, &mut observed), Ok(4));
    assert_eq!(observed, 0f32.to_le_bytes());
    assert!(device.readback(&mut retry, &mut observed).is_err());
    drop(retry);

    let info = device.device_info().clone();
    let mut executor = F32AffineExecutor::new(device);
    let inputs = BTreeMap::from([
        (
            "sample",
            bytes(&[
                0x40000000, 0xc0000000, 0x3f800000, 0x3f800000, 0x00800000, 0x7f800000, 0x80000000,
                0x7f7fffff, 0x3f800001,
            ]),
        ),
        (
            "coefficient",
            bytes(&[
                0x40400000, 0x40400000, 0x3f800000, 0x3f800000, 0x3f000000, 0, 0x3f800000,
                0x40000000, 0x3f800000,
            ]),
        ),
        (
            "intercept",
            bytes(&[
                0xc0c00000, 0x40c00000, 0x33800000, 0x33800001, 0x80000001, 0x3f800000, 0x80000000,
                0x40400000, 0x33800000,
            ]),
        ),
    ]);
    let prediction = affine(
        &mut executor,
        9,
        [
            &inputs["sample"],
            &inputs["coefficient"],
            &inputs["intercept"],
        ],
    );
    let outputs = BTreeMap::from([("prediction", prediction)]);
    assert_eq!(
        outputs["prediction"],
        bytes(&[
            0, 0, 0x3f800000, 0x3f800001, 0x003fffff, 0x7fc00000, 0x80000000, 0x7f800000,
            0x3f800002,
        ])
    );
    println!(
        "Vulkan {info:?}: sample × coefficient + intercept → prediction, nine bit-exact words"
    );
    if let Some(source) = std::env::var_os("MATRIX_VULKAN_F32_AFFINE_TEST_CORPUS") {
        support::replay_corpus(
            &source,
            "MATRIX_VULKAN_F32_AFFINE_TEST_EXPECTED",
            "MATRIX_VULKAN_F32_AFFINE_TEST_OBSERVED",
            |words, inputs| affine(&mut executor, words, inputs),
        );
    }
}
