#![cfg(all(target_os = "macos", feature = "owned-page-ingress"))]

use metal_compute::{MetalDevice, MetalPageError, MetalPageIngress, PackedWeightFormat};

#[test]
fn refuses_unsubmitted_settled_and_stale_polls() {
    let device = MetalDevice::new().expect("requires a real Metal device");
    let page_size = MetalPageIngress::page_bytes();
    let mut ingress = MetalPageIngress::new(&device, page_size);
    assert!(matches!(
        ingress.poll_widen(1),
        Err(MetalPageError::StaleGeneration)
    ));
    let generation = ingress
        .import(2, |bytes| bytes.copy_from_slice(&[0, 0x3c]))
        .unwrap();
    assert!(matches!(
        ingress.poll_widen(generation),
        Err(MetalPageError::CommandState)
    ));
    let destination = device.alloc(4).unwrap();
    let original_address = destination.as_slice().as_ptr();
    let destination = ingress
        .widen(
            &device.command_queue(),
            generation,
            PackedWeightFormat::Fp16,
            destination,
        )
        .unwrap();
    assert_eq!(destination.as_slice().as_ptr(), original_address);
    assert_eq!(destination.as_slice(), &1.0_f32.to_le_bytes());
    assert!(matches!(
        ingress.poll_widen(generation),
        Err(MetalPageError::CommandState)
    ));
    assert!(matches!(
        ingress.poll_widen(generation + 1),
        Err(MetalPageError::StaleGeneration)
    ));
}
