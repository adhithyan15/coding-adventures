#![cfg(feature = "native-vulkan")]

use std::{
    collections::BTreeMap,
    io::{BufReader, BufWriter, Read, Write},
};

use matrix_ir::{DType, Graph, GraphBuilder, Shape};
use matrix_vulkan::{
    native::{DeviceSelection, NativeMulDevice, VulkanEntry},
    AddDriver, DriverError, F32MulExecutor, F32MulPlan, I32AddPlan, MulDriver, Readback,
};

fn selected() -> NativeMulDevice {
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
    unsafe { NativeMulDevice::from_entry(VulkanEntry::load_from(path).unwrap(), selection) }
        .unwrap()
}

fn graph(words: u32, dtype: DType) -> Graph {
    let mut builder = GraphBuilder::new();
    let shape = Shape::from(&[words]);
    let first = builder.input(dtype, shape.clone());
    let second = builder.input(dtype, shape);
    let result = match dtype {
        DType::F32 => builder.mul(&first, &second),
        DType::I32 => builder.add(&first, &second),
        _ => unreachable!("only the two bounded native kernels are tested"),
    };
    builder.output(&result);
    builder.build().unwrap()
}

fn multiply(
    executor: &mut F32MulExecutor<NativeMulDevice>,
    count: u32,
    inputs: [&[u8]; 2],
) -> Vec<u8> {
    let plan = F32MulPlan::from_graph(&graph(count, DType::F32)).unwrap();
    executor.submit(plan, inputs).unwrap();
    let Readback::Complete(output) = executor.wait(10_000_000_000).unwrap() else {
        panic!("selected device did not complete the Mul command");
    };
    output
}

fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

#[test]
#[ignore = "requires an explicitly selected native Vulkan device"]
fn selected_device_replays_named_signal_and_gain_and_shares_the_command_slot() {
    let mut device = selected();
    let add = I32AddPlan::from_graph(&graph(1, DType::I32)).unwrap();
    let mul = F32MulPlan::from_graph(&graph(1, DType::F32)).unwrap();
    let input: [&[u8]; 2] = [&1f32.to_le_bytes(), &2f32.to_le_bytes()];

    let add_command = device.prepare(add, input).unwrap();
    assert!(matches!(
        device.prepare_mul(mul, input),
        Err(DriverError::Busy)
    ));
    drop(add_command);
    let mut mul_command = device.prepare_mul(mul, input).unwrap();
    device.submit(&mut mul_command).unwrap();
    assert!(matches!(device.prepare(add, input), Err(DriverError::Busy)));
    drop(mul_command);
    let add_input: [&[u8]; 2] = [&i32::MAX.to_le_bytes(), &1i32.to_le_bytes()];
    let mut add_command = device.prepare(add, add_input).unwrap();
    device.submit(&mut add_command).unwrap();
    assert_eq!(
        device.wait(&mut add_command, 10_000_000_000),
        Ok(matrix_vulkan::FenceState::Complete)
    );
    let mut wrapped = [0; 4];
    assert_eq!(device.readback(&mut add_command, &mut wrapped), Ok(4));
    assert_eq!(wrapped, i32::MIN.to_le_bytes());
    drop(add_command);

    let info = device.device_info().clone();
    let mut executor = F32MulExecutor::new(device);
    let inputs = BTreeMap::from([
        (
            "signal",
            bytes(&[
                0x3fc00000, 0x3fc00000, 0x00400000, 0x00800000, 1, 0x80000001, 0x7f7fffff,
                0x7f800000, 0xff800001, 0x80000000, 0xff800000,
            ]),
        ),
        (
            "gain",
            bytes(&[
                0x3f800001, 0x3f800003, 0x3f800001, 0x3f7fffff, 0x3f000000, 0x3f000000, 0x3f800001,
                0x80000000, 0xbf800000, 0x3f800000, 0x3f000000,
            ]),
        ),
    ]);
    let scaled = multiply(&mut executor, 11, [&inputs["signal"], &inputs["gain"]]);
    let output = BTreeMap::from([("scaled_signal", scaled)]);
    assert_eq!(
        output["scaled_signal"],
        bytes(&[
            0x3fc00002, 0x3fc00004, 0x00400000, 0x00800000, 0, 0x80000000, 0x7f800000, 0x7fc00000,
            0x7fc00000, 0x80000000, 0xff800000,
        ])
    );
    println!("Vulkan {info:?}: signal × gain → scaled_signal, 11 bit-exact words");
}

#[test]
#[ignore = "requires an explicitly selected Vulkan device and an external oracle corpus"]
fn selected_device_replays_exact_external_multiply_corpus() {
    let source = std::env::var_os("MATRIX_VULKAN_MUL_TEST_CORPUS").expect("corpus path");
    let expected =
        std::env::var_os("MATRIX_VULKAN_MUL_TEST_EXPECTED").expect("expected words path");
    let observed =
        std::env::var_os("MATRIX_VULKAN_MUL_TEST_OBSERVED").expect("observed words path");
    let mut corpus = BufReader::new(std::fs::File::open(source).unwrap());
    let mut oracle = BufReader::new(std::fs::File::open(expected).unwrap());
    let mut output = BufWriter::new(
        std::fs::File::options()
            .write(true)
            .create_new(true)
            .open(observed)
            .unwrap(),
    );
    let device = selected();
    let info = device.device_info().clone();
    let mut executor = F32MulExecutor::new(device);
    let mut counts = Vec::new();
    loop {
        let mut length = [0; 4];
        if corpus.read(&mut length[..1]).unwrap() == 0 {
            break;
        }
        corpus.read_exact(&mut length[1..]).unwrap();
        let count = u32::from_le_bytes(length);
        assert!((1..=65_536).contains(&count));
        let extent = count as usize * 4;
        let mut lhs = vec![0; extent];
        let mut rhs = vec![0; extent];
        corpus.read_exact(&mut lhs).unwrap();
        corpus.read_exact(&mut rhs).unwrap();
        let received = multiply(&mut executor, count, [&lhs, &rhs]);
        oracle.read_exact(&mut lhs).unwrap();
        assert_eq!(received, lhs, "binary32 oracle, dispatch {}", counts.len());
        output.write_all(&received).unwrap();
        counts.push(count);
    }
    assert_eq!(oracle.read(&mut [0]).unwrap(), 0);
    assert!(counts.contains(&65) && counts.contains(&65_536));
    output.flush().unwrap();
    println!(
        "Vulkan {info:?}: {} bit-exact F32 words over {counts:?}",
        counts.iter().sum::<u32>()
    );
}
