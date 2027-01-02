#![cfg(all(target_os = "macos", feature = "owned-page-ingress"))]

use metal_compute::{
    MetalDevice, MetalPageError, MetalPageIngress, MetalPageRelease, PackedWeightFormat,
};
use std::time::{Duration, Instant};

fn must_device() -> MetalDevice {
    MetalDevice::new().expect("owned-page qualification requires a real Metal device")
}

#[test]
fn widens_both_packed_formats_in_a_partial_page_and_settles_once() {
    let device = must_device();
    let queue = device.command_queue();
    for (format, words, expected) in [
        (
            PackedWeightFormat::Fp16,
            [0x8000_u16, 0x0001, 0x8001, 0x0400, 0xfc00, 0xfe00],
            [
                0x80000000_u32,
                0x33800000,
                0xb3800000,
                0x38800000,
                0xff800000,
                0x7fc00000,
            ],
        ),
        (
            PackedWeightFormat::Bf16,
            [0x8000, 0x0001, 0x8001, 0x0080, 0xff80, 0xff81],
            [
                0x80000000, 0x00010000, 0x80010000, 0x00800000, 0xff800000, 0x7fc00000,
            ],
        ),
    ] {
        let page = MetalPageIngress::page_bytes();
        let mut ingress = MetalPageIngress::new(&device, page);
        let input: Vec<_> = words.into_iter().flat_map(u16::to_le_bytes).collect();
        let id = ingress
            .import(input.len(), |prefix| prefix.copy_from_slice(&input))
            .unwrap();
        let live = ingress.snapshot(id).unwrap();
        assert_eq!((live.logical_bytes, live.charged_bytes), (12, page));
        assert_eq!(live.release, MetalPageRelease::Live);

        let mut short = device.alloc(20).unwrap();
        assert!(matches!(
            ingress.widen(&queue, id, format, &mut short),
            Err(MetalPageError::DestinationExtent)
        ));
        let mut output = device.alloc(24).unwrap();
        ingress.widen(&queue, id, format, &mut output).unwrap();
        let actual: Vec<_> = output
            .as_slice()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&bytes| u32::from_le_bytes(bytes))
            .collect();
        assert_eq!(actual, expected);
        assert!(matches!(
            ingress.widen(&queue, id, format, &mut output),
            Err(MetalPageError::CommandState)
        ));

        ingress.retire(id).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let settled = loop {
            let state = ingress.snapshot(id).unwrap();
            if state.release == MetalPageRelease::Released {
                break state;
            }
            assert!(Instant::now() < deadline, "{state:?}");
            std::thread::yield_now();
        };
        assert_eq!(
            (
                settled.charged_bytes,
                settled.callbacks,
                settled.unmap_attempts
            ),
            (0, 1, 1)
        );
        assert_eq!(ingress.retire(id).unwrap(), settled);
        ingress.acknowledge(id).unwrap();
        assert!(matches!(
            ingress.snapshot(id),
            Err(MetalPageError::StaleGeneration)
        ));
    }
}

#[test]
fn refuses_invalid_packed_extent_and_insufficient_page_capacity_before_fill() {
    let device = must_device();
    let page = MetalPageIngress::page_bytes();
    let mut admitted = MetalPageIngress::new(&device, page);
    for extent in [0, 1, page + 2, usize::MAX] {
        assert!(matches!(
            admitted.import(extent, |_| panic!("invalid extent reached fill")),
            Err(MetalPageError::LogicalExtent)
        ));
    }
    let mut capped = MetalPageIngress::new(&device, page - 1);
    assert!(matches!(
        capped.import(2, |_| panic!("budget refusal reached fill")),
        Err(MetalPageError::PageBudget)
    ));
}
