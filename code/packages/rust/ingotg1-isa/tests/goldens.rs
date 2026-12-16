//! The goldens and directed tests of spec section 8: bytes, validity, and agreement of the
//! closed form, the plain interpreter and `lane_step` on a concrete domain.

mod common;

use common::{random_state, Rng};
use ingotg1_isa::assembler::{assemble, assemble_rom, disassemble};
use ingotg1_isa::concrete::{run_group_cases, GroupCase, CASES};
use ingotg1_isa::interp::run_group;
use ingotg1_isa::reference::{closed_form, Golden};
use ingotg1_isa::state::ArrayScalar;
use ingotg1_isa::validate::validate;

#[test]
fn goldens_assemble_to_the_bytes_of_section_8() {
    let expected: [(&str, &str); 8] = [
        ("S1", "83 C3 E0 FF"),
        ("S2", "D0 E0 FF"),
        ("S3", "D0 D5 51 A2 32 B0 E3 62 CE E3 FF"),
        ("S4", "D0 D5 51 E0 FF"),
        ("S5", "D0 D6 11 C1 C1 E0 FF"),
        ("S6", "D0 95 C7 A1 46 A3 CB B3 71 E2 E5 E3 FF"),
        ("T1", "D0 91 31 A0 B3 E3 62 BC E3 E4 61 B3 CF E3 FF"),
        ("T2", "D0 96 C7 AD B0 E3 71 78 CE E3 FF"),
    ];
    for (g, (name, hex)) in Golden::ALL.iter().zip(expected) {
        assert_eq!(g.name(), name);
        let a = assemble(g.source()).unwrap();
        assert_eq!(a.hex(), hex, "{name} assembled");
        assert_eq!(g.assembled(), a);
        assert_eq!(g.image().hex(), hex, "{name} typed bytes");
        assert_eq!(a.written(), g.bytes());
        assert!(!g.image().is_empty());
    }
}

#[test]
fn every_golden_obeys_define_before_use() {
    for g in Golden::ALL {
        let report = validate(&g.image()).unwrap_or_else(|v| panic!("{}: {v}", g.name()));
        assert!(report.warnings.is_empty());
    }
}

/// One group for one `(g, y, f)`: every way of computing it must give the closed form, for
/// every lane, from a dirty start state.
fn colours_agree(golden: Golden, cases: &[GroupCase]) {
    let image = golden.image();
    let by_model = run_group_cases(&image, cases).unwrap();
    for (case, got) in cases.iter().zip(&by_model) {
        let by_interp = run_group(&image, case.start, case.g, case.y, case.f);
        assert_eq!(*got, by_interp, "{} model vs interpreter", golden.name());
        for (k, lane) in got.lanes.iter().enumerate() {
            let x = case.g.wrapping_mul(4).wrapping_add(k as u8);
            let want = closed_form(golden, x, case.y, case.f);
            assert_eq!(
                lane.d,
                want,
                "{} g={} lane {k} y={} f={}",
                golden.name(),
                case.g,
                case.y,
                case.f
            );
        }
    }
}

#[test]
fn model_interpreter_and_closed_form_agree_on_every_group_of_every_golden() {
    for golden in Golden::ALL {
        let mut rng = Rng(0xC0FFEE ^ golden as u64);
        // From the reset state, over the whole visible line (g = 0..39) and the frame wrap.
        for (y, f) in [(0u8, 0u8), (1, 1), (239, 255), (100, 0)] {
            let cases: Vec<GroupCase> = (0..40)
                .map(|g| GroupCase {
                    start: ArrayScalar::default(),
                    g,
                    y,
                    f,
                })
                .collect();
            colours_agree(golden, &cases);
        }
        // From dirty states: a valid shader's colour does not depend on the previous group.
        let cases: Vec<GroupCase> = (0..CASES)
            .map(|_| GroupCase {
                start: random_state(&mut rng),
                g: rng.below(64) as u8,
                y: rng.byte(),
                f: rng.byte(),
            })
            .collect();
        colours_agree(golden, &cases);
    }
}

#[test]
fn seeded_random_sweep_of_goldens() {
    let mut rng = Rng(0x5EED_0001);
    for _ in 0..40 {
        for golden in Golden::ALL {
            let cases: Vec<GroupCase> = (0..CASES)
                .map(|_| GroupCase {
                    start: random_state(&mut rng),
                    g: rng.below(64) as u8,
                    y: rng.byte(),
                    f: rng.byte(),
                })
                .collect();
            colours_agree(golden, &cases);
        }
    }
}

#[test]
fn s6_boundary_group_20_splits_inside_the_group() {
    let image = Golden::S6.image();
    let after = run_group(&image, ArrayScalar::default(), 20, 0, 0);
    assert_eq!(after.colours(), [48, 3, 3, 3]);
    let after = run_group(&image, ArrayScalar::default(), 19, 0, 0);
    assert_eq!(after.colours(), [48, 48, 48, 48]);
}

#[test]
fn t1_needs_mset_and_t2_narrows_downward() {
    let t1 = run_group(&Golden::T1.image(), ArrayScalar::default(), 0, 0, 0);
    assert_eq!(t1.colours(), [12, 48, 12, 48]);
    let t2 = run_group(&Golden::T2.image(), ArrayScalar::default(), 3, 0, 0);
    assert_eq!(t2.colours(), [0, 0, 63, 63]); // x = 12..15; 14 <= x
}

#[test]
fn a_shader_after_end_is_frozen_until_slot_zero() {
    // END at slot 1 then a would-be colour write: the write must not happen.
    let image = assemble("LDI r0,5 ; END ; LDI r1,9 ; OUT r0").unwrap();
    let after = run_group(&image, ArrayScalar::default(), 0, 0, 0);
    assert_eq!(after.lanes[0].r[1], 0);
    assert_eq!(after.lanes[0].c, 0);
    assert!(after.done);
    // ...and the freeze lifts at slot 0 of the next group.
    let again = run_group(&image, after, 0, 0, 0);
    assert_eq!(again.lanes[0].r[0], 5);
}

#[test]
fn the_rom_image_is_rotated_by_one() {
    for g in Golden::ALL {
        let img = g.image();
        let rom = img.rom_image();
        for (a, &byte) in rom.iter().enumerate() {
            assert_eq!(byte, img.slot((a + 1) % 16));
        }
        assert_eq!(rom, assemble_rom(g.source()).unwrap());
        // the rotation round-trips, and S1's tail is where the spec says
        assert_eq!(ingotg1_isa::ShaderImage::from_rom_image(&rom), img);
    }
    let s1 = Golden::S1.image().rom_image();
    assert_eq!(&s1[..4], &[0xC3, 0xE0, 0xFF, 0x00]);
    assert_eq!(s1[15], 0x83); // slot 0 lives at address 15
    assert_eq!(disassemble(&[0x83, 0xFF]), "LDI r0,3\nEND");
}

#[test]
fn the_very_last_out_at_slot_15_reaches_the_display_copy() {
    let src = format!("{}OUT r0", "LDI r0,3;".repeat(15));
    let image = assemble(&src).unwrap();
    assert_eq!(image.len(), 16);
    let by_interp = run_group(&image, ArrayScalar::default(), 0, 0, 0);
    let by_model = run_group_cases(
        &image,
        &[GroupCase {
            start: ArrayScalar::default(),
            g: 0,
            y: 0,
            f: 0,
        }],
    )
    .unwrap();
    assert_eq!(by_interp.colours(), [3; 4]);
    assert_eq!(by_model[0].colours(), [3; 4]);
}

#[test]
fn slot_15_loads_the_display_copy_even_when_frozen() {
    use ingotg1_isa::concrete::step_cases;
    use ingotg1_isa::state::Clock;
    let mut s = ArrayScalar {
        done: true,
        ..ArrayScalar::default()
    };
    for l in s.lanes.iter_mut() {
        l.c = 5;
    }
    let clk = Clock {
        byte: 0x83,
        t: 15,
        ..Clock::default()
    }; // LDI would be frozen
    let m = step_cases(&[(s, clk)]).unwrap().remove(0);
    let mut i = s;
    ingotg1_isa::interp::step(&mut i, &clk);
    assert_eq!(m.colours(), [5; 4]);
    assert_eq!(i.colours(), [5; 4]);
    assert_eq!(m.lanes[0].r, [0; 4]); // and nothing else moved
}
