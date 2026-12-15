//! Page-end regression tests (ING04 finding F1, slice O3).
//!
//! `FIN` and `JIN` take their page from the page of the *next* byte, because
//! the program counter has already advanced when the indirect fetch happens.
//! Observable difference only at the last byte of a page (`0x0FF`, `0x1FF`...).
//! `JCN`/`ISZ` and a `FIN` at `0x0FE` already agreed; they are locked here too.

use intel4004_gatelevel::Intel4004GateLevel;
use intel4004_simulator::Intel4004Simulator;

/// Build a gate-level and a behavioural machine with the same ROM, PC and
/// registers (everything else at reset values).
fn machines(rom: &[u8], pc: u16, regs: &[u8; 16]) -> (Intel4004GateLevel, Intel4004Simulator) {
    let mut gate = Intel4004GateLevel::new();
    gate.load_program(rom).unwrap();
    let mut st = gate.snapshot();
    st.pc = pc;
    st.registers = regs.to_vec();
    gate.restore(&st).unwrap();

    let mut sim = Intel4004Simulator::new(4096);
    sim.load_program(rom).unwrap();
    sim.pc = usize::from(pc);
    sim.registers = regs.to_vec();
    (gate, sim)
}

fn assert_same(gate: &Intel4004GateLevel, sim: &Intel4004Simulator, ctx: &str) {
    let g = gate.snapshot();
    let s = sim.snapshot();
    assert_eq!(g.accumulator, s.accumulator, "{ctx}: acc");
    assert_eq!(g.registers, s.registers, "{ctx}: regs");
    assert_eq!(g.carry, s.carry, "{ctx}: carry");
    // Behavioural PC does not wrap at 4 KiB (spec F8); gate-level does.
    assert_eq!(usize::from(g.pc), s.pc & 0xFFF, "{ctx}: pc");
    assert_eq!(g.halted, s.halted, "{ctx}: halted");
    assert_eq!(g.hw_stack, s.hw_stack, "{ctx}: stack");
    assert_eq!(g.stack_pointer, s.stack_pointer, "{ctx}: sp");
    assert_eq!(g.ram_bank, s.ram_bank, "{ctx}: bank");
    assert_eq!(g.ram_register, s.ram_register, "{ctx}: ramreg");
    assert_eq!(g.ram_character, s.ram_character, "{ctx}: ramchar");
    assert_eq!(g.rom_port, s.rom_port, "{ctx}: port");
    assert_eq!(g.ram_output, s.ram_output, "{ctx}: out");
    assert_eq!(g.ram, s.ram, "{ctx}: ram");
    assert_eq!(g.ram_status, s.ram_status, "{ctx}: status");
    assert_eq!(g.rom, s.memory, "{ctx}: rom");
}

fn blank_rom() -> Vec<u8> {
    vec![0u8; 4096]
}

#[test]
fn fin_at_last_byte_of_page_reads_next_page() {
    let mut rom = blank_rom();
    rom[0x0FF] = 0x30; // FIN P0
    rom[0x110] = 0xA5; // next page
    rom[0x010] = 0x5A; // same page (old, wrong)
    let mut regs = [0u8; 16];
    regs[0] = 0x1;
    regs[1] = 0x0; // P0 = 0x10
    let (mut gate, mut sim) = machines(&rom, 0x0FF, &regs);
    gate.step().unwrap();
    sim.step().unwrap();
    assert_same(&gate, &sim, "FIN@0FF");
    assert_eq!(gate.registers()[0], 0xA);
    assert_eq!(gate.registers()[1], 0x5);
    assert_eq!(gate.pc(), 0x100);
}

#[test]
fn jin_at_last_byte_of_page_jumps_within_next_page() {
    let mut rom = blank_rom();
    rom[0x0FF] = 0x33; // JIN P1
    let mut regs = [0u8; 16];
    regs[2] = 0x2;
    regs[3] = 0x0; // P1 = 0x20
    let (mut gate, mut sim) = machines(&rom, 0x0FF, &regs);
    gate.step().unwrap();
    sim.step().unwrap();
    assert_same(&gate, &sim, "JIN@0FF");
    assert_eq!(gate.pc(), 0x120);
}

#[test]
fn fin_jin_on_last_page_wrap_to_page_zero() {
    // 0xFFF + 1 wraps to 0x000, so the "next page" is page 0.
    let mut rom = blank_rom();
    rom[0xFFF] = 0x33; // JIN P1
    let mut regs = [0u8; 16];
    regs[2] = 0x2;
    let (mut gate, _sim) = machines(&rom, 0xFFF, &regs);
    gate.step().unwrap();
    assert_eq!(gate.pc(), 0x020);
}

#[test]
fn fin_at_second_to_last_byte_stays_on_same_page() {
    let mut rom = blank_rom();
    rom[0x0FE] = 0x30; // FIN P0
    rom[0x010] = 0x5A;
    rom[0x110] = 0xA5;
    let mut regs = [0u8; 16];
    regs[0] = 0x1;
    let (mut gate, mut sim) = machines(&rom, 0x0FE, &regs);
    gate.step().unwrap();
    sim.step().unwrap();
    assert_same(&gate, &sim, "FIN@0FE");
    assert_eq!(gate.registers()[0], 0x5);
    assert_eq!(gate.registers()[1], 0xA);
}

#[test]
fn jcn_and_isz_at_page_end_agree_and_use_next_page() {
    // JCN (always-true cond 0x8 inverts "never"), ISZ with R0 != 0 after INC.
    for pc in [0x0FEu16, 0x0FF, 0x1FE, 0x1FF] {
        for (op, arg) in [(0x18u8, 0x42u8), (0x70, 0x42), (0x71, 0x42)] {
            let mut rom = blank_rom();
            rom[usize::from(pc)] = op;
            if usize::from(pc) + 1 < 4096 {
                rom[usize::from(pc) + 1] = arg;
            }
            let (mut gate, mut sim) = machines(&rom, pc, &[0u8; 16]);
            let g = gate.step();
            let s = sim.step();
            assert_eq!(g.is_ok(), s.is_ok());
            assert_same(&gate, &sim, &format!("op {op:02X} @ {pc:03X}"));
        }
    }
    // JCN at 0x0FE: operand is on 0x0FF, target is on page 1.
    let mut rom = blank_rom();
    rom[0x0FE] = 0x18;
    rom[0x0FF] = 0x42;
    let (mut gate, _) = machines(&rom, 0x0FE, &[0u8; 16]);
    gate.step().unwrap();
    assert_eq!(gate.pc(), 0x142);
    // ISZ R0 at 0x0FE with R0=1 -> 2 != 0 -> jumps to page 1.
    let mut rom = blank_rom();
    rom[0x0FE] = 0x70;
    rom[0x0FF] = 0x42;
    let mut regs = [0u8; 16];
    regs[0] = 1;
    let (mut gate, _) = machines(&rom, 0x0FE, &regs);
    gate.step().unwrap();
    assert_eq!(gate.pc(), 0x142);
}

/// Tiny deterministic xorshift generator (no external dependency).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn byte(&mut self) -> u8 {
        (self.next() >> 24) as u8
    }
}

fn legal_byte(rng: &mut Rng) -> u8 {
    loop {
        let b = rng.byte();
        // Reject encodings both oracles refuse, and HLT so runs continue.
        if !matches!(b, 0x01..=0x0F | 0xFE | 0xFF) {
            return b;
        }
    }
}

#[test]
fn page_end_lockstep_differential_over_random_programs() {
    let mut rng = Rng(0x4004_C0DE_0000_0001);
    let first_bytes = [
        0x30u8, 0x31, 0x32, 0x33, 0x3E, 0x3F, 0x10, 0x18, 0x1F, 0x70, 0x7F, 0x20,
    ];
    let mut cases = 0;
    for iter in 0..1500 {
        let mut rom: Vec<u8> = (0..4096).map(|_| legal_byte(&mut rng)).collect();
        let page = (rng.next() % 16) as u16;
        let offset = 0xFE + (rng.next() % 2) as u16;
        let pc = page * 0x100 + offset;
        let op = if iter % 2 == 0 {
            first_bytes[(rng.next() % first_bytes.len() as u64) as usize]
        } else {
            legal_byte(&mut rng)
        };
        rom[usize::from(pc)] = op;
        let mut regs = [0u8; 16];
        for r in regs.iter_mut() {
            *r = rng.byte() & 0xF;
        }
        let (mut gate, mut sim) = machines(&rom, pc, &regs);
        // Page 0xF: the behavioural oracle has no PC wrap (spec F8), so only
        // the first step is comparable there.
        let steps = if pc >= 0xF00 { 1 } else { 4 };
        for step in 0..steps {
            let g = gate.step();
            let s = sim.step();
            assert_eq!(g.is_ok(), s.is_ok(), "iter {iter} step {step} pc {pc:03X}");
            if g.is_err() {
                break;
            }
            assert_same(
                &gate,
                &sim,
                &format!("iter {iter} step {step} op {op:02X} pc {pc:03X}"),
            );
            cases += 1;
        }
    }
    assert!(cases > 1500);
}
