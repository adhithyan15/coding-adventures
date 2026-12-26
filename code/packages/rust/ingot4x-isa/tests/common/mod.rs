//! Shared helpers for the integration tests: a seeded RNG, random whole-machine states, and
//! drivers that put each oracle in a given state, step it and read everything back.
#![allow(dead_code)]

use ingot4x_isa::env::{Env, Ram, Status, System};
use intel4004_gatelevel::{GateState, Intel4004GateLevel};
use intel4004_simulator::{Intel4004Error, Intel4004Simulator};

/// Both oracles have a 4 KiB ROM.
pub const ROM_BYTES: usize = 4096;

/// SplitMix64: a tiny, well-mixed, seedable generator.
#[derive(Clone)]
pub struct Rng(pub u64);

impl Rng {
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn nibble(&mut self) -> u8 {
        (self.next() & 0xF) as u8
    }
    pub fn byte(&mut self) -> u8 {
        (self.next() & 0xFF) as u8
    }
    pub fn bit(&mut self) -> bool {
        self.next() & 1 == 1
    }
}

/// A random machine: every core field (`sp < 3`, never halted, `dcl` any 3-bit value) and
/// every RAM, status, port and `SRC` bit.
pub fn random_system(rng: &mut Rng) -> System {
    let mut s = System::reset();
    let a = &mut s.core.arch;
    a.acc = rng.nibble();
    a.carry = rng.bit();
    for r in &mut a.regs {
        *r = rng.nibble();
    }
    a.pc = (rng.next() & 0xFFF) as u16;
    for slot in &mut a.stack {
        *slot = (rng.next() & 0xFFF) as u16;
    }
    a.stack_ptr = rng.below(3) as u8;
    s.core.dcl = rng.below(8) as u8;
    s.env = random_env(rng);
    s
}

/// Random memory, ports and a random `SRC` address (the same in every bank, as `Broadcast`
/// leaves it).
pub fn random_env(rng: &mut Rng) -> Env {
    let mut e = Env::reset();
    for bank in &mut e.ram {
        for reg in bank {
            for c in reg {
                *c = rng.nibble();
            }
        }
    }
    for bank in &mut e.status {
        for reg in bank {
            for c in reg {
                *c = rng.nibble();
            }
        }
    }
    for o in &mut e.outputs {
        *o = rng.nibble();
    }
    e.rom_port = rng.nibble();
    e.set_src(rng.byte());
    e
}

/// Everything the three machines are compared on (spec section 9.1). `pc` is modulo 2^12 and
/// `dcl` is the 2-bit bank.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snap {
    pub pc: u16,
    pub acc: u8,
    pub carry: bool,
    pub regs: [u8; 16],
    pub stack: [u16; 3],
    pub sp: u8,
    pub halted: bool,
    pub bank: u8,
    pub ram: Ram,
    pub status: Status,
    pub outputs: [u8; 4],
    pub rom_port: u8,
    pub src: (u8, u8),
}

impl Snap {
    pub fn of_model(s: &System) -> Snap {
        let a = s.core.arch;
        Snap {
            pc: a.pc & 0xFFF,
            acc: a.acc,
            carry: a.carry,
            regs: a.regs,
            stack: a.stack,
            sp: a.stack_ptr,
            halted: a.halted,
            bank: s.core.dcl & 3,
            ram: s.env.ram,
            status: s.env.status,
            outputs: s.env.outputs,
            rom_port: s.env.rom_port,
            src: s.env.src_address(s.core.dcl),
        }
    }

    /// The names of the fields on which two snapshots differ.
    pub fn diff(&self, o: &Snap) -> Vec<&'static str> {
        let mut v = Vec::new();
        macro_rules! cmp {
            ($($f:ident),*) => {$( if self.$f != o.$f { v.push(stringify!($f)); } )*};
        }
        cmp!(pc, acc, carry, regs, stack, sp, halted, bank, ram, status, outputs, rom_port, src);
        v
    }
}

/// The behavioural oracle.
pub struct Sim {
    pub cpu: Intel4004Simulator,
}

impl Sim {
    pub fn new() -> Sim {
        Sim {
            cpu: Intel4004Simulator::new(ROM_BYTES),
        }
    }

    pub fn load_rom(&mut self, rom: &[u8]) {
        self.cpu.memory.copy_from_slice(rom);
    }

    /// Put the machine in the state `s` (its ROM is left alone).
    pub fn seed(&mut self, s: &System) {
        let c = &mut self.cpu;
        let a = s.core.arch;
        c.accumulator = a.acc;
        c.registers.copy_from_slice(&a.regs);
        c.carry = a.carry;
        c.pc = usize::from(a.pc);
        c.halted = a.halted;
        c.hw_stack = a.stack;
        c.stack_pointer = usize::from(a.stack_ptr);
        c.ram = s.env.ram;
        c.ram_status = s.env.status;
        c.ram_output = s.env.outputs;
        c.ram_bank = usize::from(s.core.dcl & 3);
        let (register, character) = s.env.src_address(s.core.dcl);
        c.ram_register = usize::from(register);
        c.ram_character = usize::from(character);
        c.rom_port = s.env.rom_port;
    }

    pub fn step(&mut self) -> Result<(), Intel4004Error> {
        self.cpu.step().map(|_| ())
    }

    pub fn snap(&self) -> Snap {
        let c = &self.cpu;
        let mut regs = [0; 16];
        regs.copy_from_slice(&c.registers);
        Snap {
            pc: (c.pc & 0xFFF) as u16,
            acc: c.accumulator,
            carry: c.carry,
            regs,
            stack: c.hw_stack,
            sp: c.stack_pointer as u8,
            halted: c.halted,
            bank: c.ram_bank as u8,
            ram: c.ram,
            status: c.ram_status,
            outputs: c.ram_output,
            rom_port: c.rom_port,
            src: (c.ram_register as u8, c.ram_character as u8),
        }
    }
}

/// The gate-level oracle.
pub struct Gate {
    pub cpu: Intel4004GateLevel,
    rom: Vec<u8>,
}

impl Gate {
    pub fn new() -> Gate {
        Gate {
            cpu: Intel4004GateLevel::new(),
            rom: vec![0; ROM_BYTES],
        }
    }

    pub fn load_rom(&mut self, rom: &[u8]) {
        self.rom = rom.to_vec();
    }

    pub fn seed(&mut self, s: &System) {
        let a = s.core.arch;
        let (register, character) = s.env.src_address(s.core.dcl);
        let state = GateState {
            accumulator: a.acc,
            registers: a.regs.to_vec(),
            carry: a.carry,
            rom: self.rom.clone(),
            pc: a.pc,
            halted: a.halted,
            hw_stack: a.stack.to_vec(),
            stack_pointer: usize::from(a.stack_ptr),
            ram: s.env.ram.map(|b| b.map(|r| r.to_vec()).to_vec()).to_vec(),
            ram_status: s
                .env
                .status
                .map(|b| b.map(|r| r.to_vec()).to_vec())
                .to_vec(),
            ram_output: s.env.outputs.to_vec(),
            ram_bank: usize::from(s.core.dcl & 3),
            ram_register: usize::from(register),
            ram_character: usize::from(character),
            rom_port: s.env.rom_port,
        };
        self.cpu.restore(&state).expect("a valid state");
    }

    pub fn step(&mut self) -> Result<(), Intel4004Error> {
        self.cpu.step().map(|_| ())
    }

    pub fn snap(&self) -> Snap {
        let s = self.cpu.snapshot();
        let mut regs = [0; 16];
        regs.copy_from_slice(&s.registers);
        let mut stack = [0; 3];
        stack.copy_from_slice(&s.hw_stack);
        let mut ram: Ram = [[[0; 16]; 4]; 4];
        let mut status: Status = [[[0; 4]; 4]; 4];
        for b in 0..4 {
            for r in 0..4 {
                ram[b][r].copy_from_slice(&s.ram[b][r]);
                status[b][r].copy_from_slice(&s.ram_status[b][r]);
            }
        }
        let mut outputs = [0; 4];
        outputs.copy_from_slice(&s.ram_output);
        Snap {
            pc: s.pc & 0xFFF,
            acc: s.accumulator,
            carry: s.carry,
            regs,
            stack,
            sp: s.stack_pointer as u8,
            halted: s.halted,
            bank: s.ram_bank as u8,
            ram,
            status,
            outputs,
            rom_port: s.rom_port,
            src: (s.ram_register as u8, s.ram_character as u8),
        }
    }
}
