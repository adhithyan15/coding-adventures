#![cfg(feature = "native-vulkan")]

use matrix_ir::{DType, Graph, GraphBuilder, Shape};
use matrix_vulkan::{
    native::{DeviceSelection, NativeDevice, VulkanEntry},
    AddDriver, DriverError, FenceState, I32AddExecutor, I32AddPlan, Readback,
};

fn add_graph(words: u32) -> Graph {
    let shape = Shape::from(&[words]);
    let mut graph = GraphBuilder::new();
    let left = graph.input(DType::I32, shape.clone());
    let right = graph.input(DType::I32, shape);
    let sum = graph.add(&left, &right);
    graph.output(&sum);
    graph.build().unwrap()
}

#[test]
#[ignore = "requires an explicitly supplied Vulkan implementation and selected device"]
fn selected_vulkan_device_adds_i32_words_offscreen() {
    let path = std::env::var_os("MATRIX_VULKAN_TEST_LIBRARY").expect("trusted Vulkan library path");
    assert!(std::path::Path::new(&path).is_absolute());
    let settings = DeviceSelection {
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
    let invalid = unsafe {
        NativeDevice::from_entry(
            VulkanEntry::load_from(&path).unwrap(),
            DeviceSelection {
                device_index: usize::MAX,
                ..settings
            },
        )
    };
    assert!(matches!(invalid, Err(DriverError::Unavailable(_))));
    let mut device =
        unsafe { NativeDevice::from_entry(VulkanEntry::load_from(&path).unwrap(), settings) }
            .unwrap();
    let info = device.device_info().clone();
    direct_driver_preserves_one_owned_slot(&mut device);
    let mut executor = I32AddExecutor::new(device);
    let mut words_checked = 0;
    for count in [1, 2, 63, 64, 65, 4096, 65_536] {
        let graph = add_graph(count);
        let plan = I32AddPlan::from_graph(&graph).unwrap();
        let left: Vec<_> = (0..count as i32)
            .flat_map(|i| {
                let value = if i % 2 == 0 { i32::MAX } else { i32::MIN };
                value.wrapping_sub(i).to_le_bytes()
            })
            .collect();
        let right: Vec<_> = (0..count as i32)
            .flat_map(|i| {
                if i % 2 == 0 {
                    (i + 1).to_le_bytes()
                } else {
                    (-i).to_le_bytes()
                }
            })
            .collect();
        executor.submit(plan, [&left, &right]).unwrap();
        let output = match executor.wait(0).unwrap() {
            Readback::Complete(output) => output,
            Readback::Pending => match executor.wait(10_000_000_000).unwrap() {
                Readback::Complete(output) => output,
                Readback::Pending => panic!("selected Vulkan device did not complete"),
            },
        };
        let cpu = matrix_cpu::run_graph_on_cpu(&graph, &[left, right]).unwrap();
        assert_eq!(output.len(), plan.byte_len());
        assert_eq!(output, cpu[0], "I32 wrapping parity, count={count}");
        words_checked += count;
    }
    println!("Vulkan {info:?}: {words_checked} I32 words bit-identical to native CPU");
}

fn direct_driver_preserves_one_owned_slot(device: &mut NativeDevice) {
    let plan = I32AddPlan::from_graph(&add_graph(1)).unwrap();
    let inputs: [&[u8]; 2] = [&i32::MIN.to_le_bytes(), &(-1_i32).to_le_bytes()];
    let prepared = device.prepare(plan, inputs).unwrap();
    assert!(matches!(
        device.prepare(plan, inputs),
        Err(DriverError::Busy)
    ));
    drop(prepared);

    let mut pending = device.prepare(plan, inputs).unwrap();
    device.submit(&mut pending).unwrap();
    assert!(matches!(
        device.prepare(plan, inputs),
        Err(DriverError::Busy)
    ));
    drop(pending);

    let mut complete = device.prepare(plan, inputs).unwrap();
    device.submit(&mut complete).unwrap();
    assert_eq!(
        device.wait(&mut complete, 10_000_000_000),
        Ok(FenceState::Complete)
    );
    assert!(matches!(
        device.prepare(plan, inputs),
        Err(DriverError::Busy)
    ));
    let mut output = [0; 4];
    assert_eq!(device.readback(&mut complete, &mut output), Ok(4));
    assert_eq!(output, i32::MAX.to_le_bytes());
    drop(complete);
    drop(device.prepare(plan, inputs).unwrap());
}
