//! Two votes on random programs.
//!
//! * `ingot4-isa` was written separately from the oracle core this model wraps, so agreement on
//!   Ingot-4's 21 opcodes is a second opinion on the wrapper.
//! * `intel4004-simulator` run by itself, against the chip in its loop-back wiring, checks that
//!   the wrapper does not disturb the other instructions. It is the same core, so it says
//!   nothing about the core.

use cpu_lockstep::ArchState;
use ingot4_isa::concrete::{step_scalar, Case};
use ingot4_isa::Isa;
use ingot4m_sim::{Config, Ingot4m, InputSync, PortWiring, ROM_BYTES};
use intel4004_simulator::Intel4004Simulator;

struct Rng(u64);

impl Rng {
    fn byte(&mut self) -> u8 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 32) as u8
    }
}

#[test]
fn agrees_with_the_ingot4_step_model_on_its_subset() {
    let isa = Isa::new(12).unwrap();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    // Every opcode row Ingot-4 defines; 0x2_ only even (FIM), and the F row it knows.
    let opcodes: Vec<u8> = (0..=255u8)
        .filter(|&b| match b >> 4 {
            0x1 | 0x4 | 0x5 | 0x8..=0xD => true,
            0x2 => b & 1 == 0,
            0xF => matches!(b & 0xF, 0..=7 | 9),
            _ => b == 0x00,
        })
        .collect();
    let mut compared = 0u32;
    for _ in 0..1_500 {
        let rom: Vec<u8> = (0..ROM_BYTES)
            .map(|_| {
                let i = usize::from(rng.byte()) * 256 + usize::from(rng.byte());
                opcodes[i % opcodes.len()]
            })
            .collect();
        let mut chip = Ingot4m::with_config(
            &rom,
            Config {
                wiring: PortWiring::Pins,
                sync: InputSync::Direct,
            },
        )
        .unwrap();
        let mut model = ArchState::default();
        for _ in 0..100 {
            let pin = rng.byte() & 1 == 0;
            chip.set_test_pin(pin);
            let pc = usize::from(model.pc);
            // Stay where both can go: the 4004 leaves the ROM, Ingot-4 does not.
            if pc + 1 >= ROM_BYTES {
                break;
            }
            let case = Case {
                state: model,
                byte0: rom[pc],
                byte1: rom[pc + 1],
                // Ingot-4's TEST is active high (PF46); Ingot-4X's is active low (ING04 3.5).
                test: !pin,
            };
            let (after, _) = step_scalar(&isa, &case, None).unwrap();
            let Ok(report) = chip.step() else {
                assert!(usize::from(after.pc) >= ROM_BYTES, "refused inside the ROM");
                break;
            };
            model = after;
            let s = chip.snapshot();
            assert_eq!(
                (s.pc, s.acc, s.carry, s.regs.to_vec(), s.sp),
                (
                    model.pc,
                    model.acc,
                    model.carry,
                    model.regs.to_vec(),
                    model.stack_ptr
                ),
                "after {:02X} at {pc:03X}",
                report.opcode.unwrap_or(0)
            );
            assert_eq!(s.stack.to_vec(), model.stack.to_vec());
            compared += 1;
        }
    }
    assert!(compared > 20_000, "only {compared} steps compared");
}

#[test]
fn loop_back_wiring_matches_the_bare_oracle() {
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let mut compared = 0u32;
    for _ in 0..3_000 {
        // Defined bytes only. No DCL: the chip has one RAM bank and the oracle four.
        let rom: Vec<u8> = (0..ROM_BYTES)
            .map(|_| match rng.byte() {
                0x01..=0x0F | 0xFD..=0xFF => 0xE2,
                b => b,
            })
            .collect();
        let mut chip = Ingot4m::with_config(
            &rom,
            Config {
                wiring: PortWiring::LoopBack,
                sync: InputSync::TwoFlop,
            },
        )
        .unwrap();
        let mut oracle = Intel4004Simulator::new(ROM_BYTES);
        oracle.load_program(&rom).unwrap();
        for _ in 0..200 {
            let a = chip.step();
            let b = oracle.step();
            assert_eq!(a.is_ok(), b.is_ok());
            if a.is_err() {
                break;
            }
            let s = chip.snapshot();
            assert_eq!(
                (s.acc, s.carry, usize::from(s.pc), s.regs.to_vec()),
                (
                    oracle.accumulator,
                    oracle.carry,
                    oracle.pc,
                    oracle.registers.clone()
                )
            );
            assert_eq!(
                (s.ram, s.status, s.rom_port, s.ram_port),
                (
                    oracle.ram[0],
                    oracle.ram_status[0],
                    oracle.rom_port,
                    oracle.ram_output[0]
                )
            );
            compared += 1;
        }
    }
    assert!(compared > 20_000, "only {compared} steps compared");
}
