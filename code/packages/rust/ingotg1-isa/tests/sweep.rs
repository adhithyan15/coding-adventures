//! Seeded random sweeps: `lane_step` on the concrete domain against the plain interpreter,
//! clock by clock over every byte, and group by group over random 16-byte programs (valid or
//! not: the model and the interpreter must agree even on shaders the validator rejects).

mod common;

use common::{random_state, Rng};
use ingotg1_isa::concrete::{run_group_cases, step_cases, GroupCase, CASES};
use ingotg1_isa::interp::{run_group, step};
use ingotg1_isa::state::Clock;
use ingotg1_isa::ShaderImage;

#[test]
fn every_byte_every_slot_random_state_model_equals_interpreter() {
    let mut rng = Rng(0xA11_B17E5);
    for round in 0..400 {
        let cases: Vec<_> = (0..CASES)
            .map(|i| {
                let clk = Clock {
                    byte: ((round * CASES + i) % 256) as u8, // sweeps all 256 bytes evenly
                    t: rng.below(16) as u8,
                    g: rng.below(64) as u8,
                    y: rng.byte(),
                    f: rng.byte(),
                };
                (random_state(&mut rng), clk)
            })
            .collect();
        let got = step_cases(&cases).unwrap();
        for ((s, clk), g) in cases.iter().zip(&got) {
            let mut want = *s;
            step(&mut want, clk);
            assert_eq!(*g, want, "{s:?} {clk:?}");
        }
    }
}

#[test]
fn random_sixteen_byte_programs_model_equals_interpreter() {
    let mut rng = Rng(0xD15EA5E);
    for _ in 0..300 {
        let bytes: Vec<u8> = (0..16)
            .map(|_| {
                // bias towards the rarer families so MSET / MNOT / END / compares all occur
                match rng.below(8) {
                    0 => 0xE4,
                    1 => 0xE5,
                    2 => 0x60 | rng.byte() & 0x1F,
                    3 => 0xE0 | (rng.byte() & 3),
                    _ => rng.byte(),
                }
            })
            .collect();
        let image = ShaderImage::new(&bytes).unwrap();
        let cases: Vec<GroupCase> = (0..CASES)
            .map(|_| GroupCase {
                start: random_state(&mut rng),
                g: rng.below(64) as u8,
                y: rng.byte(),
                f: rng.byte(),
            })
            .collect();
        let got = run_group_cases(&image, &cases).unwrap();
        for (c, g) in cases.iter().zip(&got) {
            assert_eq!(
                *g,
                run_group(&image, c.start, c.g, c.y, c.f),
                "{bytes:02X?}"
            );
        }
    }
}
