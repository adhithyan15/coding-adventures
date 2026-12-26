//! The `cbus4` traffic of real 4004 programs, derived from `intel4004-simulator`.
//!
//! The simulator is the historical oracle: written long before this monitor, it knows nothing of
//! it.  For each instruction it executes, the traffic is what ING04 section 5.2 and the step
//! model (`ISA-ingot4x-step-model.md` sections 3 and 4) say the core puts on the bus, and
//! `rdata` is what the simulator's own memory and ports answer, read **before** the step.
//!
//! Where ING04 leaves a field free ("don't care"), this file fills it with changing garbage, so
//! that a slave that reads a field it may not read is caught.  During `SRC` the free `opa` walks
//! through all sixteen values.

use intel4004_simulator::*;

/// One clock of the bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub exec: u64,
    pub src_strobe: u64,
    pub src: u64,
    pub cm_rom: u64,
    pub cm_ram: u64,
    pub opa: u64,
    pub wdata: u64,
    /// What a correct bus answers this clock.
    pub rdata: u64,
    /// The mnemonic of the instruction (empty on a fetch clock).
    pub mnemonic: [u8; 3],
}

impl Clock {
    pub fn input(&self, name: &str, rdata: u64) -> u64 {
        match name {
            "exec" => self.exec,
            "src_strobe" => self.src_strobe,
            "src" => self.src,
            "cm_rom" => self.cm_rom,
            "cm_ram" => self.cm_ram,
            "opa" => self.opa,
            "wdata" => self.wdata,
            "rdata" => rdata,
            _ => 0,
        }
    }

    pub fn is(&self, m: &str) -> bool {
        &self.mnemonic[..m.len().min(3)] == m.as_bytes()
    }
}

/// A named program.
pub struct Program {
    pub name: &'static str,
    pub code: Vec<u8>,
}

fn pair(v: &[u8], p: usize) -> u64 {
    (u64::from(v[2 * p]) << 4) | u64::from(v[2 * p + 1])
}

/// Run `code` to its `HLT` and give the bus clocks.
pub fn traffic(code: &[u8]) -> Vec<Clock> {
    let mut sim = Intel4004Simulator::new(4096);
    sim.load_program(code).unwrap();
    let mut out = Vec::new();
    let mut n: u64 = 0;
    let garbage = |n: &mut u64| {
        *n = n.wrapping_mul(29).wrapping_add(7);
        *n
    };
    let idle = |n: &mut u64| Clock {
        exec: 0,
        src_strobe: 0,
        src: garbage(n) & 0xFF,
        cm_rom: 0,
        cm_ram: 0,
        opa: garbage(n) & 0xF,
        wdata: garbage(n) & 0xF,
        rdata: 0,
        mnemonic: [0; 3],
    };
    let mut src_count: u64 = 0;
    for _ in 0..100_000 {
        if sim.halted {
            return out;
        }
        let before = sim.snapshot();
        let trace = sim.step().unwrap();
        // A two-byte instruction and FIN spend one clock with `exec = 0`.
        if trace.raw2.is_some() || (trace.raw >> 4 == 3 && trace.raw & 1 == 0) {
            out.push(idle(&mut n));
        }
        let mut c = idle(&mut n);
        c.exec = 1;
        let mut m = trace.mnemonic.bytes();
        for slot in &mut c.mnemonic {
            *slot = m.next().unwrap_or(0);
        }
        let (bank, reg, ch) = (before.ram_bank, before.ram_register, before.ram_character);
        if trace.raw >> 4 == 2 && trace.raw & 1 == 1 {
            c.src_strobe = 1;
            c.src = pair(&before.registers, usize::from((trace.raw & 0xF) >> 1));
            c.cm_ram = 1 << bank;
            c.opa = src_count % 16; // free: walk all sixteen values
            src_count += 1;
        } else if trace.raw >> 4 == 0xE && trace.raw != 0xE3 {
            let opa = u64::from(trace.raw & 0xF);
            c.opa = opa;
            c.wdata = u64::from(trace.accumulator_before);
            if opa == 2 || opa == 0xA {
                c.cm_rom = 1;
            } else {
                c.cm_ram = 1 << bank;
            }
            c.rdata = match opa {
                0x8 | 0x9 | 0xB => u64::from(before.ram[bank][reg][ch]),
                0xC..=0xF => u64::from(before.ram_status[bank][reg][opa as usize - 0xC]),
                0xA => u64::from(before.rom_port),
                _ => 0,
            };
            // The oracle's own data path agrees with what we put on the bus.
            if matches!(opa, 0x9 | 0xA | 0xC..=0xF) {
                assert_eq!(
                    u64::from(trace.accumulator_after),
                    c.rdata,
                    "{}",
                    trace.mnemonic
                );
            }
        }
        out.push(c);
    }
    panic!("the program did not halt");
}

/// Write every data character of every bank and read it back, in loops.
fn fill_and_read() -> Vec<u8> {
    let mut p = Vec::new();
    for bank in 0..4u8 {
        let (fim, data) = encode_fim(0, (bank & 3) << 4);
        p.extend([encode_ldm(bank), encode_dcl(), fim, data]);
        let (fim2, d2) = encode_fim(1, 0); // R2 counts 16 turns
        p.extend([fim2, d2]);
        let top = p.len();
        p.extend([
            encode_src(0),
            encode_ld(1),
            encode_iac(),
            encode_wrm(),
            encode_src(0),
            encode_clb(),
            encode_rdm(),
            encode_inc(1),
        ]);
        let (isz, at) = encode_isz(2, (top & 0xFF) as u8);
        p.extend([isz, at]);
        assert_eq!(top >> 8, p.len() >> 8, "the loop stays in one page");
    }
    p.push(encode_hlt());
    p
}

/// Status characters, `ADM`/`SBM` and a decimal add.
fn status_and_arithmetic() -> Vec<u8> {
    let mut p = Vec::new();
    for bank in [0u8, 2] {
        let (f, d) = encode_fim(0, (0x10 * (bank + 1)) | 5);
        p.extend([encode_ldm(bank), encode_dcl(), f, d, encode_src(0)]);
        p.extend([encode_ldm(9), encode_wrm()]);
        for (k, wr) in [encode_wr0(), encode_wr1(), encode_wr2(), encode_wr3()]
            .into_iter()
            .enumerate()
        {
            p.extend([encode_ldm(k as u8 * 3 + 2), wr]);
        }
        p.extend([encode_rd0(), encode_rd1(), encode_rd2(), encode_rd3()]);
        p.extend([encode_ldm(4), encode_clc(), encode_adm(), encode_daa()]);
        p.extend([encode_stc(), encode_sbm(), encode_rdm(), encode_wpm()]);
    }
    p.push(encode_hlt());
    p
}

/// ROM port writes and reads, RAM output ports of every bank.
fn ports() -> Vec<u8> {
    let mut p = Vec::new();
    for v in 0..16u8 {
        p.extend([encode_ldm(v), encode_wrr(), encode_ldm(0), encode_rdr()]);
    }
    for v in 0..16u8 {
        for bank in 0..4u8 {
            p.extend([
                encode_ldm(bank),
                encode_dcl(),
                encode_ldm((v + 5 * bank) & 15),
                encode_wmp(),
            ]);
        }
        p.extend([encode_ldm(15 - v), encode_wrr(), encode_rdr()]);
    }
    p.push(encode_hlt());
    p
}

/// `SRC` then `DCL` then access: the latched address follows the bank (oracle behaviour, F18),
/// plus a `FIN`, a `JUN` and a call, so the fetch clocks appear.
fn src_dcl_order() -> Vec<u8> {
    let (f, d) = encode_fim(0, 0x21);
    let mut p = vec![f, d, encode_ldm(1), encode_dcl(), encode_src(0)];
    p.extend([
        encode_ldm(7),
        encode_wrm(),
        encode_ldm(2),
        encode_dcl(),
        encode_ldm(11),
    ]);
    p.extend([
        encode_wrm(),
        encode_rdm(),
        encode_ldm(1),
        encode_dcl(),
        encode_rdm(),
    ]);
    p.extend([encode_fin(1), encode_src(1), encode_rdm(), encode_rdr()]);
    let (jun, lo) = encode_jun((p.len() + 2) as u16);
    p.extend([jun, lo, encode_nop(), encode_hlt()]);
    p
}

/// The replay programs.
pub fn programs() -> Vec<Program> {
    let mk = |name, code| Program { name, code };
    vec![
        mk("fill-and-read", fill_and_read()),
        mk("status-and-arithmetic", status_and_arithmetic()),
        mk("ports", ports()),
        mk("src-dcl-order", src_dcl_order()),
    ]
}
