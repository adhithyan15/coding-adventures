#![allow(dead_code)] // each test binary uses a different part of this shared harness

//! Shared test harness: a uniform handle on the two oracles and the probe runner.
//!
//! ## How a probe works
//!
//! The oracles expose no register setters, so every probe builds its starting state the way a
//! program would, by *executing a prologue*:
//!
//! ```text
//! 0x0000  MVI A, v ; ORA A          flags <- the flags of the byte v, CY = 0
//! (opt.)  MVI A, 0x80 ; RLC         CY <- 1 (a rotate changes CY only: Z, S, P stay)
//!         MVI B..L, x ; MVI A, a    the seven registers
//!         CAL 0x0100                one return address on the stack (so returns have a target)
//! 0x0100  <the byte under test> 0x34 0xD2     operand bytes: immediate 0x34, jump target 0x1234
//! ```
//!
//! Everything else in the 16 KiB image is pseudo-random, so a read of the wrong address or a
//! write to the wrong address shows up as a difference. The snapshot taken just before the
//! byte under test is `pre`; the one after it is `post`.

use coding_adventures_intel8008_gatelevel::GateLevelCpu;
use coding_adventures_intel8008_simulator::{Intel8008Error, Intel8008State, Simulator, Trace};

pub use coding_adventures_intel8008_simulator::Flags;

/// The two oracles behind one interface. They have the same method names but no shared trait.
pub enum Cpu {
    Sim(Box<Simulator>),
    /// The gate-level model is slow to write memory (about 25 microseconds a byte, measured),
    /// so it keeps a *shadow* of what its memory holds and `load` writes only the difference.
    Gate(Box<GateLevelCpu>, Vec<u8>),
}

impl Cpu {
    pub fn sim() -> Cpu {
        Cpu::Sim(Box::new(Simulator::new()))
    }
    pub fn gate() -> Cpu {
        Cpu::Gate(Box::new(GateLevelCpu::new()), vec![0; 16384])
    }
    pub fn name(&self) -> &'static str {
        match self {
            Cpu::Sim(_) => "intel8008-simulator",
            Cpu::Gate(..) => "intel8008-gatelevel",
        }
    }
    pub fn reset(&mut self) {
        match self {
            Cpu::Sim(c) => c.reset(),
            Cpu::Gate(c, _) => c.reset(),
        }
    }
    /// Load a whole 16 KiB image (the gate-level model writes only the bytes that differ).
    pub fn load_image(&mut self, image: &[u8]) {
        match self {
            Cpu::Sim(c) => c.load_program(image, 0).unwrap(),
            Cpu::Gate(c, shadow) => {
                let mut i = 0;
                while i < image.len() {
                    if image[i] == shadow[i] {
                        i += 1;
                        continue;
                    }
                    // Extend the segment over small gaps: one call is cheaper than several.
                    let mut end = i + 1;
                    let mut gap = 0;
                    while end + gap < image.len() && gap < 8 {
                        if image[end + gap] != shadow[end + gap] {
                            end += gap + 1;
                            gap = 0;
                        } else {
                            gap += 1;
                        }
                    }
                    c.load_program(&image[i..end], i).unwrap();
                    shadow[i..end].copy_from_slice(&image[i..end]);
                    i = end;
                }
            }
        }
    }
    /// Load a few bytes at an address (small programs: the `0x3FFF` boundary tests).
    pub fn load(&mut self, bytes: &[u8], at: usize) {
        match self {
            Cpu::Sim(c) => c.load_program(bytes, at).unwrap(),
            Cpu::Gate(c, shadow) => {
                c.load_program(bytes, at).unwrap();
                shadow[at..at + bytes.len()].copy_from_slice(bytes);
            }
        }
    }
    /// Tell the handle what the memory holds now (after a step that may have written it).
    pub fn sync(&mut self, memory: &[u8]) {
        if let Cpu::Gate(_, shadow) = self {
            shadow.copy_from_slice(memory);
        }
    }
    pub fn step(&mut self) -> Result<Trace, Intel8008Error> {
        match self {
            Cpu::Sim(c) => c.step(),
            Cpu::Gate(c, _) => c.step(),
        }
    }
    pub fn snapshot(&self) -> Intel8008State {
        match self {
            Cpu::Sim(c) => c.snapshot(),
            Cpu::Gate(c, _) => c.snapshot(),
        }
    }
    pub fn set_input_port(&mut self, port: usize, value: u8) {
        match self {
            Cpu::Sim(c) => c.set_input_port(port, value).unwrap(),
            Cpu::Gate(c, _) => c.set_input_port(port, value).unwrap(),
        }
    }
}

/// Where the byte under test sits, and what its operand bytes are.
pub const PC_UNDER_TEST: u16 = 0x0100;
pub const OPERAND_0: u8 = 0x34;
/// `0xD2 & 0x3F = 0x12`: the top two bits of the high address byte are ignored (3.5, `PC`).
pub const OPERAND_1: u8 = 0xD2;
pub const TARGET: u16 = 0x1234;

/// Register slots in `Intel8008State::registers` (the instruction codes; slot 6 is unused).
pub const GPR: [usize; 7] = [0, 1, 2, 3, 4, 5, 7];
pub const SLOT_H: usize = 4;
pub const SLOT_L: usize = 5;
pub const SLOT_A: usize = 7;

/// The starting state of a probe.
#[derive(Clone, Debug)]
pub struct Setup {
    /// B, C, D, E, H, L, A in that order (so index 6 is A, not the unused slot).
    pub regs: [u8; 7],
    /// The flag source byte: Z, S, P of this value become the flags.
    pub v: u8,
    pub cy: bool,
    pub ports: [u8; 8],
    /// If set, the byte at `{H[5:0], L}` is forced to this value.
    pub mem_at_m: Option<u8>,
}

impl Setup {
    /// The M address of this setup, `{H[5:0], L}`.
    pub fn m_addr(&self) -> usize {
        (((self.regs[4] & 0x3F) as usize) << 8) | self.regs[5] as usize
    }
}

/// Six base setups. Together they give every one of C, Z, S, P both values, and Z, S, P are
/// told apart from each other (so a wrong `cond` letter cannot hide). No register holds 0x34
/// (the immediate), the ports differ from every register, and `{H[5:0],L}` is far from code.
pub fn base_setups() -> Vec<Setup> {
    let flag_sources: [(u8, bool); 6] = [
        (0x00, false), // Z=1 S=0 P=1 CY=0
        (0x80, true),  // Z=0 S=1 P=0 CY=1
        (0x01, false), // Z=0 S=0 P=0 CY=0
        (0x03, true),  // Z=0 S=0 P=1 CY=1
        (0x81, false), // Z=0 S=1 P=1 CY=0
        (0x00, true),  // Z=1 S=0 P=1 CY=1
    ];
    flag_sources
        .iter()
        .enumerate()
        .map(|(i, &(v, cy))| {
            let k = i as u8;
            Setup {
                // H sometimes has bits 7:6 set, which must not change the M address.
                regs: [
                    0x11 + k * 0x13,
                    0x22 + k * 0x07,
                    0x39 + k * 0x05,
                    0x4B + k * 0x11,
                    [0x25, 0xE6, 0x17, 0x9B, 0x2C, 0x5D][i],
                    0x31 + k * 0x1B,
                    0x5A + k * 0x0D,
                ],
                v,
                cy,
                ports: std::array::from_fn(|p| 0xA1 + (p as u8) * 0x0B + k),
                mem_at_m: None,
            }
        })
        .collect()
}

/// A tiny deterministic generator (xorshift32): the image must be the same on every run.
fn filler() -> Vec<u8> {
    let mut x: u32 = 0x1234_5678;
    (0..16384)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 8) as u8
        })
        .collect()
}

/// The prologue bytes for a setup, and the address just after it (the return address).
pub fn prologue(s: &Setup) -> (Vec<u8>, u16) {
    let mut p = vec![0x3E, s.v, 0xB7]; // MVI A,v ; ORA A
    if s.cy {
        p.extend_from_slice(&[0x3E, 0x80, 0x02]); // MVI A,0x80 ; RLC
    }
    for (i, code) in [0x06u8, 0x0E, 0x16, 0x1E, 0x26, 0x2E, 0x3E]
        .iter()
        .enumerate()
    {
        p.push(*code);
        p.push(s.regs[i]);
    }
    p.extend_from_slice(&[0x7E, 0x00, 0x01]); // CAL 0x0100
    let ret = p.len() as u16;
    (p, ret)
}

/// What one probe saw.
pub struct Outcome {
    pub pre: Intel8008State,
    pub result: Result<Trace, Intel8008Error>,
    pub post: Intel8008State,
    pub ret_addr: u16,
    pub m_addr: usize,
}

/// Run `byte` (followed by the two operand bytes) from a setup on one oracle.
pub fn run(cpu: &mut Cpu, byte: u8, s: &Setup) -> Outcome {
    static IMAGE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let mut image = IMAGE.get_or_init(filler).clone();
    let (pro, ret_addr) = prologue(s);
    image[..pro.len()].copy_from_slice(&pro);
    let at = PC_UNDER_TEST as usize;
    image[at..at + 3].copy_from_slice(&[byte, OPERAND_0, OPERAND_1]);
    let m_addr = s.m_addr();
    assert!(m_addr >= 0x400, "M must not point into the code area");
    if let Some(v) = s.mem_at_m {
        image[m_addr] = v;
    }
    cpu.reset();
    cpu.load_image(&image);
    for (p, v) in s.ports.iter().enumerate() {
        cpu.set_input_port(p, *v);
    }
    // The prologue: MVI/ORA/(MVI/RLC)/7 x MVI/CAL.
    let steps = 2 + if s.cy { 2 } else { 0 } + 7 + 1;
    for _ in 0..steps {
        cpu.step().expect("the prologue must execute");
    }
    let pre = cpu.snapshot();
    // The prologue must have produced the flags the setup intends (z, s, p of `v`; cy as asked),
    // or the condition checks would silently weaken.
    let want = Flags {
        carry: s.cy,
        zero: s.v == 0,
        sign: s.v & 0x80 != 0,
        parity: s.v.count_ones().is_multiple_of(2),
    };
    assert_eq!(
        pre.flags, want,
        "prologue flags for v={:#04x} cy={}",
        s.v, s.cy
    );
    assert_eq!(pre.stack[0], PC_UNDER_TEST);
    assert_eq!(pre.stack_depth, 1);
    let result = cpu.step();
    let post = cpu.snapshot();
    cpu.sync(&post.memory[..]);
    Outcome {
        pre,
        result,
        post,
        ret_addr,
        m_addr,
    }
}

/// The flag of a condition letter.
pub fn flag(f: &Flags, letter: char) -> bool {
    match letter {
        'C' => f.carry,
        'Z' => f.zero,
        'S' => f.sign,
        'P' => f.parity,
        _ => unreachable!(),
    }
}
