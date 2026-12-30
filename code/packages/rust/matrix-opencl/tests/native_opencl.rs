#![cfg(feature = "native-opencl")]

mod support;

use matrix_opencl::native::{NativeDevice, OpenClLibrary};
use matrix_opencl::{DeviceError, OpenClExecutor};
use matrix_runtime::Runtime;
use std::sync::Arc;

#[test]
#[ignore = "requires an explicitly selected physical OpenCL GPU and trusted driver library"]
fn physical_gpu_reads_the_same_named_frozen_bias_graph() {
    let path =
        std::env::var("OPENCL_TEST_LIBRARY").expect("supply trusted absolute OpenCL library");
    assert!(std::path::Path::new(&path).is_absolute());
    let platform: usize = std::env::var("OPENCL_TEST_PLATFORM")
        .unwrap()
        .parse()
        .unwrap();
    let gpu: usize = std::env::var("OPENCL_TEST_GPU").unwrap().parse().unwrap();
    // The invoking test application chooses the trusted driver and exact device.
    let unavailable =
        unsafe { NativeDevice::from_library(OpenClLibrary::new(&path).unwrap(), usize::MAX, gpu) };
    assert!(matches!(unavailable, Err(DeviceError::Unavailable(_))));
    let device =
        unsafe { NativeDevice::from_library(OpenClLibrary::new(&path).unwrap(), platform, gpu) }
            .unwrap();
    let name = device.device_name().to_owned();
    let mut runtime = Runtime::new(matrix_cpu::profile());
    let executor = Arc::new(OpenClExecutor::attach(device, &mut runtime).unwrap());
    let fixture = support::named_fixture();
    let expected = support::cpu(&fixture);
    let actual = support::replay(&fixture, &executor);
    assert_eq!(actual.len(), fixture.output_names.len());
    assert_eq!(actual, expected);
    for column in actual {
        assert_eq!(
            column
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(u32::from_le_bytes)
                .collect::<Vec<_>>(),
            [
                0xc000_0000,
                0x8000_0000,
                2,
                0x0080_0000,
                0,
                0x4c80_0000,
                0x7f80_0000,
                0
            ]
        );
    }
    println!(
        "OpenCL GPU {name}: {} to {}, {} bit-exact values",
        fixture.input_name,
        fixture.output_names.join(", "),
        expected.iter().map(|bytes| bytes.len() / 4).sum::<usize>()
    );
}
