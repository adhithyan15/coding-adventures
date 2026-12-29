use super::sample::Sample;
use super::*;

fn check(sample: Sample) -> Result<ImageReport, ImageFault> {
    check_image(&sample.build())
}

#[test]
fn a_good_image_passes_with_its_size_and_constructor_count() {
    let report = check(Sample::default()).unwrap();
    assert_eq!(report.constructors, 2);
    assert_eq!(report.binary_bytes, 0x108);
    let empty = Sample {
        constructors: 0,
        ..Sample::default()
    };
    assert_eq!(check(empty).unwrap().constructors, 0);
}

/// The image of #24278: the table linked and loaded in RAM.
#[test]
fn a_table_loaded_in_ram_is_outside_flash() {
    let sample = Sample {
        table_address: 0x2000_0AB0,
        table_load: 0x2000_0AB0,
        ..Sample::default()
    };
    assert_eq!(
        check(sample),
        Err(ImageFault::OutsideFlash {
            load_address: 0x2000_0AB0,
            bytes: 8
        })
    );
}

#[test]
fn a_table_must_run_from_where_it_is_stored_and_fill_the_walked_range() {
    for sample in [
        // Stored in flash, to be copied to RAM: nothing copies it.
        Sample {
            table_address: 0x2000_0000,
            ..Sample::default()
        },
        Sample {
            end_skew: 4,
            ..Sample::default()
        },
        Sample {
            end_skew: 2,
            ..Sample::default()
        },
        Sample {
            end_skew: 0u32.wrapping_sub(4),
            ..Sample::default()
        },
    ] {
        assert_eq!(check(sample), Err(ImageFault::Constructors));
    }
}

#[test]
fn the_walker_and_its_symbols_are_required() {
    let uncalled = Sample {
        call_walker: false,
        ..Sample::default()
    };
    assert_eq!(check(uncalled), Err(ImageFault::WalkerNeverCalled));
    for name in [TABLE_START, TABLE_END, WALKER] {
        let sample = Sample {
            omit: Some(name),
            ..Sample::default()
        };
        assert_eq!(check(sample), Err(ImageFault::MissingSymbol(name)));
    }
}

#[test]
fn older_initializer_sections_are_refused() {
    for code_section in [".init", ".ctors", ".ctors.00100"] {
        let sample = Sample {
            code_section,
            ..Sample::default()
        };
        assert_eq!(check(sample), Err(ImageFault::UnrunInitializers));
    }
    let other = Sample {
        code_section: ".initial",
        ..Sample::default()
    };
    assert!(check(other).is_ok());
}

#[test]
fn an_image_that_does_not_start_at_flash_is_refused() {
    let sample = Sample {
        vector_load: FLASH_START + 0x200,
        ..Sample::default()
    };
    assert_eq!(check(sample), Err(ImageFault::NoVectorTable));
    let low = Sample {
        vector_load: 0,
        ..Sample::default()
    };
    assert!(matches!(check(low), Err(ImageFault::OutsideFlash { .. })));
}

#[test]
fn anything_unreadable_is_a_fault_never_a_pass() {
    let good = Sample::default().build();
    for len in 0..good.len() {
        assert!(check_image(&good[..len]).is_err(), "cut at {len}");
    }
    // Every single corrupted byte either still checks or faults; no panic.
    for at in 0..good.len() {
        for value in [0x00, 0x7F, 0xFF] {
            let mut bad = good.clone();
            bad[at] = value;
            let _ = check_image(&bad);
        }
    }
    let mut not_elf = good;
    not_elf[0] = 0;
    assert_eq!(check_image(&not_elf), Err(ImageFault::Malformed));
}

/// Against the encodings of the Thumb `BL` and `B.W`.
#[test]
fn thumb_branches_decode_forwards_and_back() {
    assert_eq!(branch_target(0x4000, 0xF000, 0xF802), Some(0x4008));
    // bl to itself - 4: offset -8.
    assert_eq!(branch_target(0x4008, 0xF7FF, 0xFFFC), Some(0x4004));
    assert_eq!(branch_target(0x4000, 0xF000, 0xB802), Some(0x4008));
    assert_eq!(branch_target(0x4000, 0x4770, 0x4770), None);
    assert_eq!(branch_target(0x4000, 0xF000, 0x8002), None);
}

#[test]
fn an_image_must_leave_headroom_in_flash() {
    // The sample's table is the last thing it loads: two words.
    let ending_free = |free| {
        let table = FLASH_END - free - 8;
        check(Sample {
            table_address: table,
            table_load: table,
            ..Sample::default()
        })
    };
    assert!(ending_free(FLASH_HEADROOM).is_ok());
    for free_bytes in [FLASH_HEADROOM - 4, 0] {
        assert_eq!(
            ending_free(free_bytes),
            Err(ImageFault::NoHeadroom { free_bytes })
        );
    }
}
