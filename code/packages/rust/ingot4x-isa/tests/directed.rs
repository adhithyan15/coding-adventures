//! Spec section 9.3: every one of the 240 defined bytes (`00`, `01`, `10..FD`) run on the
//! system model and both oracles from seeded states, exhaustive over the instruction's
//! footprint where that is small, with the rest of the machine sampled from a fixed seed.
//! Page-end addresses are directed cases, not left to chance.
//!
//! Every case here is one both oracles vote on (no two-byte instruction at `0xFFF`), so the
//! count of votes is the count of cases.

mod common;

use common::{random_system, Gate, Rng, Sim, Snap, ROM_BYTES};
use ingot4x_isa::env::{system_step, System};
use ingot4x_isa::opcodes::{describe, Class};
use ingot4x_isa::{Isa, TEST_PIN_NOT_ASSERTED};

/// The footprint of `byte0`: how many states to seed, and how to shape state `k`.
///
/// `k` is decoded into the fields the instruction reads; everything else stays random.
fn footprint(byte0: u8) -> u32 {
    let lo = byte0 & 0xF;
    match describe(byte0).mnemonic {
        "ADD" | "SUB" => 16 * 16 * 2,
        "ADM" | "SBM" => 16 * 16 * 2,
        "LD" | "XCH" => 16 * 16,
        "INC" | "ISZ" => 16 * 2,
        "JCN" => 16 * 2 * 2,
        "BBL" => 16 * 2 * 3,
        "JMS" => 24,
        "RDM" | "RD0" | "RD1" | "RD2" | "RD3" => 16 * 2 * 4,
        "WRM" | "WMP" | "WR0" | "WR1" | "WR2" | "WR3" | "WRR" | "RDR" | "WPM" => 16 * 2 * 4,
        "DCL" => 16 * 2,
        _ if byte0 >= 0xF0 => 16 * 2,
        "FIN" | "JIN" | "SRC" | "FIM" => 32 + u32::from(lo & 1),
        _ => 32,
    }
}

fn shape(s: &mut System, byte0: u8, k: u32) {
    let r = usize::from(byte0 & 0xF);
    let a = &mut s.core.arch;
    let (x, y, z) = ((k & 0xF) as u8, ((k >> 4) & 0xF) as u8, (k >> 8) & 1 == 1);
    match describe(byte0).mnemonic {
        "ADD" | "SUB" => {
            a.acc = x;
            a.regs[r] = y;
            a.carry = z;
        }
        "ADM" | "SBM" => {
            a.acc = x;
            a.carry = z;
            let bank = usize::from(s.core.dcl & 3);
            let (reg, ch) = s.env.src_address(s.core.dcl);
            s.env.ram[bank][usize::from(reg)][usize::from(ch)] = y;
        }
        "LD" | "XCH" => {
            a.acc = x;
            a.regs[r] = y;
        }
        "INC" | "ISZ" => {
            a.regs[r] = x;
            a.carry = y & 1 == 1;
        }
        "JCN" => {
            a.acc = x;
            a.carry = y & 1 == 1;
        }
        "BBL" => {
            a.acc = x;
            a.carry = y & 1 == 1;
            a.stack_ptr = ((k >> 5) % 3) as u8;
        }
        "JMS" => a.stack_ptr = (k % 3) as u8,
        _ => {
            a.acc = x;
            a.carry = y & 1 == 1;
            s.core.dcl = (s.core.dcl & 4) | ((y >> 1) & 3);
        }
    }
}

/// The addresses of section 6 (and the last two bytes of the address space).
const PAGE_ENDS: [u16; 8] = [0x0FD, 0x0FE, 0x0FF, 0x100, 0x3FF, 0xEFF, 0xFFE, 0xFFF];

struct Bench {
    isa: Isa,
    sim: Sim,
    gate: Gate,
    rom: Vec<u8>,
}

impl Bench {
    fn new(seed: u64) -> Bench {
        let mut rng = Rng(seed);
        let rom: Vec<u8> = (0..ROM_BYTES).map(|_| rng.byte()).collect();
        let mut sim = Sim::new();
        let mut gate = Gate::new();
        sim.load_rom(&rom);
        gate.load_rom(&rom);
        Bench {
            isa: Isa::new(12).unwrap(),
            sim,
            gate,
            rom,
        }
    }

    /// One instruction `byte0` (second byte `byte1`) from `system`, at `system.pc`.
    fn check(&mut self, system: System, byte0: u8, byte1: u8) {
        let pc = usize::from(system.core.arch.pc);
        let old = (self.rom[pc], self.rom[(pc + 1) & 0xFFF]);
        self.rom[(pc + 1) & 0xFFF] = byte1;
        self.rom[pc] = byte0;
        self.sim.cpu.memory[(pc + 1) & 0xFFF] = byte1;
        self.sim.cpu.memory[pc] = byte0;
        self.gate.load_rom(&self.rom);
        self.sim.seed(&system);
        self.gate.seed(&system);

        let mut model = system;
        system_step(
            &self.isa,
            &mut model,
            &self.rom,
            TEST_PIN_NOT_ASSERTED,
            true,
            None,
        )
        .unwrap();
        self.sim.step().expect("the behavioural oracle votes");
        self.gate.step().expect("the gate-level oracle votes");
        let mine = Snap::of_model(&model);
        let (sim, gate) = (self.sim.snap(), self.gate.snap());
        assert_eq!(
            sim.diff(&gate),
            [""; 0],
            "FINDING: oracles differ, {byte0:#04x}"
        );
        assert_eq!(
            mine.diff(&gate),
            [""; 0],
            "byte {byte0:#04x} at {pc:#05x}\nbefore {system:?}\nmodel {mine:?}\ngate  {gate:?}"
        );
        (self.rom[pc], self.rom[(pc + 1) & 0xFFF]) = old;
        self.sim.cpu.memory[pc] = old.0;
        self.sim.cpu.memory[(pc + 1) & 0xFFF] = old.1;
    }

    /// All states of one byte; returns the number of cases both oracles voted on.
    fn run_byte(&mut self, byte0: u8) -> u64 {
        let mut rng = Rng(0xD1EC_7ED0 ^ u64::from(byte0).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let two = describe(byte0).length == 2;
        let mut voted = 0;
        for k in 0..footprint(byte0) {
            let mut s = random_system(&mut rng);
            shape(&mut s, byte0, k);
            if two && s.core.arch.pc == 0xFFF {
                s.core.arch.pc = 0xFFE;
            }
            self.check(s, byte0, rng.byte());
            voted += 1;
        }
        if matches!(
            describe(byte0).mnemonic,
            "JCN" | "ISZ" | "JIN" | "FIN" | "JUN" | "JMS" | "BBL"
        ) {
            for &pc in &PAGE_ENDS {
                if two && pc == 0xFFF {
                    continue;
                }
                let mut s = random_system(&mut rng);
                s.core.arch.pc = pc;
                self.check(s, byte0, rng.byte());
                voted += 1;
            }
        }
        voted
    }
}

/// The bytes of one group (the groups are split so the test harness runs them in parallel).
fn run_group(bytes: impl Iterator<Item = u8>, seed: u64) {
    let mut bench = Bench::new(seed);
    let mut total = 0;
    for byte0 in bytes {
        if describe(byte0).class == Class::Undefined {
            continue;
        }
        let voted = bench.run_byte(byte0);
        assert!(voted > 0, "{byte0:#04x} was not voted on");
        total += voted;
    }
    println!("directed: {total} instructions agreed by both oracles");
}

macro_rules! groups {
    ($($name:ident: $lo:literal..=$hi:literal),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                run_group($lo..=$hi, 0x5EED_0000 + $lo);
            }
        )*
        /// The groups above cover every defined byte exactly once.
        #[test]
        fn the_groups_cover_all_240_defined_bytes() {
            let mut all: Vec<u8> = Vec::new();
            $( all.extend($lo..=$hi); )*
            all.sort_unstable();
            assert_eq!(all, (0..=255u8).collect::<Vec<_>>());
            let defined = all.iter().filter(|&&b| describe(b).class != Class::Undefined).count();
            assert_eq!(defined, 240);
        }
    };
}

groups! {
    control_00_to_2f: 0x00..=0x2F,
    indirect_and_jumps_30_to_5f: 0x30..=0x5F,
    inc_isz_60_to_7f: 0x60..=0x7F,
    add_80_to_8f: 0x80..=0x8F,
    sub_90_to_9f: 0x90..=0x9F,
    loads_a0_to_df: 0xA0..=0xDF,
    memory_and_accumulator_e0_to_ff: 0xE0..=0xFF,
}
