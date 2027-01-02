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

        assert!(matches!(
            ingress.widen(&queue, id, format, device.alloc(20).unwrap()),
            Err(MetalPageError::DestinationExtent)
        ));
        let output = device.alloc(24).unwrap();
        let address = output.as_slice().as_ptr();
        let output = ingress.widen(&queue, id, format, output).unwrap();
        assert_eq!(output.as_slice().as_ptr(), address);
        let actual: Vec<_> = output
            .as_slice()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&bytes| u32::from_le_bytes(bytes))
            .collect();
        assert_eq!(actual, expected);
        assert!(matches!(
            ingress.widen(&queue, id, format, device.alloc(24).unwrap()),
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

fn independently_widen(word: u16, exponent_width: u32, fraction_width: u32, bias: i32) -> u32 {
    let raw = u32::from(word);
    let sign = (raw & 0x8000) << 16;
    let all_ones = (1 << exponent_width) - 1;
    let exponent = (raw >> fraction_width) & all_ones;
    let fraction = raw & ((1 << fraction_width) - 1);
    if exponent == all_ones {
        return if fraction == 0 {
            sign | 0x7f800000
        } else {
            0x7fc00000
        };
    }
    let fraction = f64::from(fraction) / f64::from(1 << fraction_width);
    let absolute = if exponent == 0 {
        fraction * 2.0_f64.powi(1 - bias)
    } else {
        (1.0 + fraction) * 2.0_f64.powi(exponent as i32 - bias)
    };
    sign | (absolute as f32).to_bits()
}

#[test]
fn real_metal_widens_every_packed_word_and_reuses_only_acknowledged_slots() {
    let device = must_device();
    let queue = device.command_queue();
    let lanes = MetalPageIngress::page_bytes() / 2;
    for (format, exp, fraction, bias) in [
        (PackedWeightFormat::Fp16, 5, 10, 15),
        (PackedWeightFormat::Bf16, 8, 7, 127),
    ] {
        let mut ingress = MetalPageIngress::new(&device, MetalPageIngress::page_bytes());
        for start in (0..=usize::from(u16::MAX)).step_by(lanes) {
            let end = (start + lanes).min(1 + usize::from(u16::MAX));
            let logical_bytes = 2 * (end - start);
            let id = ingress
                .import(logical_bytes, |packed| {
                    let (words, remainder) = packed.as_chunks_mut::<2>();
                    assert!(remainder.is_empty());
                    for (word, dst) in (start..end).zip(words) {
                        *dst = (word as u16).to_le_bytes();
                    }
                })
                .unwrap();
            let output = ingress
                .widen(&queue, id, format, device.alloc(2 * logical_bytes).unwrap())
                .unwrap();
            let (words, remainder) = output.as_slice().as_chunks::<4>();
            assert!(remainder.is_empty());
            for (word, actual) in (start..end).zip(words) {
                assert_eq!(
                    u32::from_le_bytes(*actual),
                    independently_widen(word as u16, exp, fraction, bias),
                    "{format:?} word 0x{word:04x}"
                );
            }
            ingress.retire(id).unwrap();
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let result = ingress.snapshot(id).unwrap();
                if result.release == MetalPageRelease::Released {
                    assert_eq!(
                        (
                            result.callbacks,
                            result.unmap_attempts,
                            result.charged_bytes
                        ),
                        (1, 1, 0)
                    );
                    break;
                }
                assert!(Instant::now() < deadline, "{result:?}");
                std::thread::sleep(Duration::from_millis(1));
            }
            ingress.acknowledge(id).unwrap();
        }
    }
}
