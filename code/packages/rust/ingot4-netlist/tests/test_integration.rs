//! G3 integration: all six blocks wired into a tiny datapath (`mini_core`),
//! driven by hand-assembled and random v1 programs, and compared after every
//! retired instruction against the behavioural `intel4004-simulator`.
//!
//! This is **not** the CPU (pins, Tiny Tapeout wrapper and the lock-step harness
//! are work item #20797); it is just enough control (a phase flop, an
//! instruction register and `HALTED`) to run real instruction sequences through
//! the decoder, ALU, accumulator/carry, register file, PC and return stack.
//!
//! ```text
//!   byte ─► cur = phase ? IR : byte ─► decode ──► control lines
//!   regfile ─► (b_imm ? imm : Rn) ─► ALU ◄─ ACC/CY ──► acc_cy
//!   PC ──(next)──► JMS push ─► return stack ──(top)──► BBL ─► PC load
//!                  JCN page ◄─ PC.next          JUN/JMS/JCN targets ─► PC load
//! ```

mod common;

use common::*;
use gate_netlist_format::Netlist;
use hardware_vm::hnl::HnlSimulator;
use hnl_builder::datapath::is_zero;
use hnl_builder::{Bus, NetlistBuilder, Sig};
use ingot4_netlist::*;
use intel4004_simulator::Intel4004Simulator;

/// Close a feedback loop: drive the pre-allocated wires `to` from `from`.
fn stitch(b: &mut NetlistBuilder, from: &[Sig], to: &[Sig]) {
    for (&f, &t) in from.iter().zip(to) {
        b.cell_into("BUF", &[f], t);
    }
}

/// Build the mini-core at PC width `w` (8 or 12).
fn mini_core(w: usize) -> Netlist {
    assert!(w == 8 || w == 12);
    let mut b = NetlistBuilder::new("mini_core");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let byte = b.input("byte", 8);
    let test = b.input_bit("test");
    let peek_en = b.input_bit("peek_en");
    let peek_addr = b.input("peek_addr", 4);
    let one = b.konst(true);

    // Control state, with feedback wires allocated up front.
    let phase = b.wire("phase_q");
    let halted = b.wire("halted_q");
    let ir = b.wires("ir_q", 8);
    let acc_fb = b.wires("acc_fb", 4);
    let cy_fb = b.wires("cy_fb", 1);
    let lv_fb = b.wires("lv_fb", w);
    let load_fb = b.wires("load_fb", 1);

    // Fetch/decode.
    let cur = b.mux_bus(&byte, &ir, phase);
    let ctl = decode(&mut b, &cur, phase);
    let run = b.not(halted);
    let g = |b: &mut NetlistBuilder, s: Sig| b.and(s, run);
    let acc_we = g(&mut b, ctl.acc_we);
    let cy_we = g(&mut b, ctl.cy_we);
    let xch = g(&mut b, ctl.xch_we);
    let fim = g(&mut b, ctl.fim_we);
    let push = g(&mut b, ctl.push);
    let pop = g(&mut b, ctl.ret);
    let next_phase = g(&mut b, ctl.next_phase);
    let halt = g(&mut b, ctl.halt);

    // Program counter: advances while running; loads `lv` when `load`.
    let pco = pc(&mut b, &lv_fb, load_fb[0], run, clk, rst);

    // Register file: port 0 = XCH (acc -> Rn) or FIM high half; port 1 = FIM low.
    let lo4: Bus = cur[..4].to_vec();
    let we0 = b.or(xch, fim);
    let hi_nibble: Bus = byte[4..].to_vec();
    let lo_nibble: Bus = byte[..4].to_vec();
    let d0 = b.mux_bus(&acc_fb, &hi_nibble, fim);
    let w0 = RegWrite {
        we: we0,
        addr: lo4.clone(),
        data: d0,
    };
    let odd_addr: Bus = vec![one, cur[1], cur[2], cur[3]];
    let w1 = RegWrite {
        we: fim,
        addr: odd_addr,
        data: lo_nibble,
    };
    let raddr = b.mux_bus(&lo4, &peek_addr, peek_en);
    let rdata = regfile(&mut b, clk, rst, &w0, &w1, &raddr);

    // ALU and accumulator/carry.
    let opb = b.mux_bus(&rdata, &lo4, ctl.b_imm);
    let alu_o = alu(&mut b, &ctl.alu_op, &acc_fb, &opb, cy_fb[0]);
    let (acc, cy) = acc_cy(&mut b, &alu_o.result, acc_we, alu_o.cy_out, cy_we, clk, rst);
    stitch(&mut b, &acc, &acc_fb);
    stitch(&mut b, &[cy], &cy_fb);

    // Return stack: JMS pushes pc+1 (= address after the 2-byte JMS).
    let stk = return_stack(&mut b, push, pop, &pco.next, clk, rst);

    // JCN condition and the three kinds of jump target.
    let acc_zero = is_zero(&mut b, &acc);
    let taken = jcn_taken(&mut b, &lo4, acc_zero, cy, test);
    let mut jump_tgt: Bus = byte.clone();
    let mut jcn_tgt: Bus = byte.clone();
    if w == 12 {
        jump_tgt.extend_from_slice(&cur[..4]); // {IR[3:0], byte2}
        jcn_tgt.extend_from_slice(&pco.next[8..12]); // page of the next instruction
    }
    let t1 = b.mux_bus(&jcn_tgt, &jump_tgt, ctl.jump);
    let lv = b.mux_bus(&t1, &stk.top, ctl.ret);
    stitch(&mut b, &lv, &lv_fb);
    let jt = b.and(ctl.jcn, taken);
    let any = b.or_n(&[ctl.ret, ctl.jump, jt]);
    let load = b.and(any, run);
    stitch(&mut b, &[load], &load_fb);

    // Control flops: phase, instruction register, HALTED.
    b.dff_r_into(next_phase, clk, rst, phase);
    b.reg_we_into(&byte, next_phase, clk, rst, &ir);
    let halted_next = b.or(halted, halt);
    b.dff_r_into(halted_next, clk, rst, halted);

    b.output_bus("pc", &pco.q);
    b.output_bus("acc", &acc);
    b.output_sig("cy", cy);
    b.output_sig("halted", halted);
    b.output_sig("phase", phase);
    b.output_bus("peek", &rdata);
    b.finish().expect("mini-core builds")
}

/// What a lock-step run covered.
#[derive(Default, Debug)]
struct Stats {
    retired: usize,
    /// mnemonic (first word) -> times executed
    hist: std::collections::BTreeMap<String, usize>,
    /// deepest JMS nesting reached (BBL on an empty stack counts as 0)
    max_depth: usize,
}

/// Run `rom` on the netlist and the behavioural simulator in lock-step.
fn lockstep(nl: &Netlist, w: u32, rom: &[u8], max_steps: usize) -> Result<Stats, String> {
    let mut stats = Stats::default();
    let mut depth = 0usize;
    let mut sim = HnlSimulator::new(nl).map_err(|e| format!("{e:?}"))?;
    let mut oracle = Intel4004Simulator::new(4096);
    oracle.load_program(rom).map_err(|e| format!("{e:?}"))?;
    sim.set_input("rst", 1).unwrap();
    sim.set_input("rst", 0).unwrap();
    let mask = (1u64 << w) - 1;
    let mut retired = 0;
    let mut clocks = 0;
    while retired < max_steps && clocks < 4 * max_steps {
        let pc = sim.read("pc").unwrap() as usize;
        sim.set_input("byte", u64::from(rom.get(pc).copied().unwrap_or(0)))
            .unwrap();
        sim.tick("clk").unwrap();
        clocks += 1;
        if sim.read("phase").unwrap() == 1 {
            continue; // first byte of a two-byte instruction
        }
        // An instruction has retired: step the oracle and compare everything.
        if oracle.halted {
            break;
        }
        let trace = oracle.step().map_err(|e| format!("oracle: {e:?}"))?;
        retired += 1;
        let name = trace
            .mnemonic
            .split_whitespace()
            .next()
            .unwrap_or("?")
            .to_string();
        match name.as_str() {
            "JMS" => depth += 1,
            "BBL" => depth = depth.saturating_sub(1),
            _ => {}
        }
        stats.max_depth = stats.max_depth.max(depth);
        *stats.hist.entry(name).or_insert(0) += 1;
        let ctx = format!("after #{retired} {} @{:#x}", trace.mnemonic, trace.address);
        let eq = |what: &str, got: u64, want: u64| -> Result<(), String> {
            if got == want {
                Ok(())
            } else {
                Err(format!("{ctx}: {what} got {got:#x} want {want:#x}"))
            }
        };
        // The oracle's PC is 12 bits; at W=8 the netlist's is 8.  The
        // stimulus keeps code inside the low page, and this makes sure: a
        // masked compare must never hide an oracle PC past the netlist's
        // reach.
        if oracle.pc as u64 > mask {
            return Err(format!(
                "{ctx}: oracle pc {:#x} is outside the {mask:#x} the netlist can hold",
                oracle.pc
            ));
        }
        eq("pc", sim.read("pc").unwrap(), oracle.pc as u64)?;
        eq(
            "acc",
            sim.read("acc").unwrap(),
            u64::from(oracle.accumulator),
        )?;
        eq("cy", sim.read("cy").unwrap(), u64::from(oracle.carry))?;
        eq(
            "halted",
            sim.read("halted").unwrap(),
            u64::from(oracle.halted),
        )?;
        sim.set_input("peek_en", 1).unwrap();
        for r in 0..16u64 {
            sim.set_input("peek_addr", r).unwrap();
            eq(
                &format!("R{r}"),
                sim.read("peek").unwrap(),
                u64::from(oracle.registers[r as usize]),
            )?;
        }
        sim.set_input("peek_en", 0).unwrap();
        if oracle.halted {
            break;
        }
    }
    stats.retired = retired;
    Ok(stats)
}

#[test]
fn the_mini_core_validates_and_has_the_documented_flop_budget() {
    for (w, flops) in [(8usize, 113), (12, 129)] {
        let nl = mini_core(w);
        assert!(nl.validate().ok(), "{:?}", nl.validate().errors);
        let flat = nl.flatten().unwrap();
        assert!(flat.validate().ok());
        // PF46's budget (113 / 129) counts the 9 fetch-state flops as
        // phase + 8 IR; the mini-core has exactly those plus HALTED.
        assert_eq!(flop_count(&nl), flops, "w={w}");
    }
}

#[test]
fn ldm5_xch_r2_ldm7_add_r2() {
    // LDM 5; XCH R2; LDM 7; ADD R2; HLT  ->  ACC = 12, R2 = 5, CY = 0.
    let rom = [0xD5, 0xB2, 0xD7, 0x82, 0x01];
    for w in [8u32, 12] {
        let nl = mini_core(w as usize);
        let n = lockstep(&nl, w, &rom, 100).unwrap_or_else(|e| panic!("w={w}: {e}"));
        assert_eq!(n.retired, 5);
        // and the netlist, on its own, really ends at ACC = 12
        let mut sim = HnlSimulator::new(&nl).unwrap();
        for _ in 0..5 {
            let pc = sim.read("pc").unwrap() as usize;
            sim.set_input("byte", u64::from(rom.get(pc).copied().unwrap_or(0)))
                .unwrap();
            sim.tick("clk").unwrap();
        }
        assert_eq!(sim.read("acc").unwrap(), 12);
        assert_eq!(sim.read("cy").unwrap(), 0);
        assert_eq!(sim.read("halted").unwrap(), 1);
    }
}

#[test]
fn nested_calls_wrap_the_stack_and_return_values_flow_through_bbl() {
    // _start: JMS f1; HLT.  f1 -> f2 -> f3 -> f4 (a FOURTH nested call overwrites
    // the oldest return address, so the unwinding BBL chain ends in the wrong
    // place exactly as on the oracle); every BBL N loads N into ACC.
    let mut rom = vec![0u8; 0x100];
    let code: &[(usize, &[u8])] = &[
        (0x00, &[0x50, 0x10, 0x01]), // JMS f1 ; HLT
        (0x10, &[0x50, 0x20, 0xC1]), // f1: JMS f2 ; BBL 1
        (0x20, &[0x50, 0x30, 0xC2]), // f2: JMS f3 ; BBL 2
        (0x30, &[0x50, 0x40, 0xC3]), // f3: JMS f4 ; BBL 3
        (0x40, &[0xD9, 0xC4]),       // f4: LDM 9 ; BBL 4
    ];
    for (at, bytes) in code {
        rom[*at..*at + bytes.len()].copy_from_slice(bytes);
    }
    for w in [8u32, 12] {
        let nl = mini_core(w as usize);
        lockstep(&nl, w, &rom, 200).unwrap_or_else(|e| panic!("w={w}: {e}"));
    }
}

#[test]
fn every_opcode_in_one_program() {
    // Exercises all 21 opcodes, both JCN senses and both carry polarities.
    let rom: Vec<u8> = vec![
        0x00, // NOP
        0xF0, // CLB
        0xD7, // LDM 7
        0xB1, // XCH R1        (R1=7, ACC=0)
        0xD9, // LDM 9
        0xF1, // CLC
        0x81, // ADD R1        16 -> ACC=0, CY=1
        0xF3, // CMC           CY=0
        0xF2, // IAC           ACC=1
        0xF4, // CMA           ACC=14
        0xF5, // RAL
        0xF6, // RAR
        0xF7, // TCC
        0xD3, // LDM 3
        0xB2, // XCH R2
        0xD5, // LDM 5
        0x92, // SUB R2        5-3: no borrow
        0xF9, // TCS
        0x21, 0xA7, // FIM P0? (0x21 is SRC: NOP in v1!)  [see OBSERVED in the decoder tests]
        0x22, 0xB4, // FIM P1,0xB4 -> R2=0xB R3=0x4
        0xA2, // LD R2
        0x14, 0x20, // JCN 4 (ACC==0) -> not taken (ACC=11)
        0x1C, 0x1E, // JCN 0xC (ACC!=0) -> taken to 0x1E
        0xD1, // (skipped) LDM 1
        0xD2, // (skipped) LDM 2
        0x40, 0x23, // JUN 0x023  (at 0x1E)
        0xD4, // padding
        0xD5, // padding
        0xD6, // padding     (0x21, 0x22)
        0x50, 0x2B, // JMS 0x02B  (at 0x23)
        0xDF, // LDM 15  (return lands here, 0x25)
        0x01, // HLT
        0x00, 0x00, 0x00, 0x00, 0x00, // pad to 0x2B
        0xC6, // BBL 6   (at 0x2B)
    ];
    for w in [8u32, 12] {
        let nl = mini_core(w as usize);
        lockstep(&nl, w, &rom, 300).unwrap_or_else(|e| panic!("w={w}: {e}"));
    }
}

/// A byte that is safe to execute as an opcode when a jump lands on it (or on
/// the operand it came from): a one-byte v1 opcode.  Anything else is either
/// out of the v1 subset (the oracle implements INC, ISZ, SRC, I/O, ... which
/// are NOPs here) or rejected by the oracle (`UnknownOpcode`): the comparison
/// would be of different machines, not of a bug.
fn is_safe_byte(b: u8) -> bool {
    b == 0x00 || matches!(b >> 4, 0x8..=0xD) || (b >> 4 == 0xF && matches!(b & 0xF, 0..=7 | 9))
}

/// A random jump/FIM operand that is a safe byte (and inside the code region
/// at W = 8).
fn safe_operand(rng: &mut Rng, w: u32) -> u8 {
    loop {
        let b = rng.below(256) as u8;
        if is_safe_byte(b) && (w == 12 || b < 0xEE) {
            return b;
        }
    }
}

/// Random v1 programs: lock-step for hundreds of instructions each.
fn random_program(rng: &mut Rng, w: u32) -> Vec<u8> {
    let limit: u64 = if w == 8 { 0xEE } else { 0x3F0 };
    let mut rom = vec![0u8; 4096];
    let mut at = 0usize;
    while at < limit as usize - 3 {
        let reg = rng.below(16) as u8;
        let addr_hi = if w == 8 { 0 } else { rng.below(4) as u8 };
        let addr_lo = safe_operand(rng, w);
        let bytes: Vec<u8> = match rng.below(24) {
            0 => vec![0x00],
            1 => vec![0xD0 | reg],
            2 | 3 => vec![0xA0 | reg],
            4 | 5 => vec![0xB0 | reg],
            6 | 7 => vec![0x80 | reg],
            8 | 9 => vec![0x90 | reg],
            10 => vec![0xF2],
            11 => vec![0xF4],
            12 => vec![0xF1],
            13 => vec![0xF3],
            14 => vec![0xF7],
            15 => vec![0xF0],
            16 => vec![0xF5 + rng.below(2) as u8],
            17 => vec![0xF9],
            18 => vec![0x20 | (reg & 0xE), addr_lo],
            19 => vec![0x10 | reg, addr_lo],
            20 => vec![0x40 | addr_hi, addr_lo],
            21 => vec![0x50 | addr_hi, addr_lo],
            22 => vec![0xC0 | reg],
            _ => {
                if rng.below(20) == 0 {
                    vec![0x01]
                } else {
                    vec![0xD0 | reg]
                }
            }
        };
        rom[at..at + bytes.len()].copy_from_slice(&bytes);
        at += bytes.len();
    }
    // Guard: past the program, `JUN 0` so a run never leaves the PC width.
    let mut g = limit as usize;
    while g + 1 < if w == 8 { 256 } else { 4096 } {
        rom[g] = 0x40;
        rom[g + 1] = 0x00;
        g += 2;
    }
    rom
}

#[test]
fn random_programs_run_in_lockstep_with_the_behavioural_simulator() {
    for w in [8u32, 12] {
        let nl = mini_core(w as usize);
        let mut rng = Rng::new(1000 + u64::from(w));
        let mut all = Stats::default();
        for p in 0..25 {
            let rom = random_program(&mut rng, w);
            let s =
                lockstep(&nl, w, &rom, 400).unwrap_or_else(|e| panic!("w={w} program {p}: {e}"));
            all.retired += s.retired;
            all.max_depth = all.max_depth.max(s.max_depth);
            for (k, v) in s.hist {
                *all.hist.entry(k).or_insert(0) += v;
            }
        }
        assert!(
            all.retired > 2_000,
            "w={w}: only {} instructions",
            all.retired
        );
        // Every v1 mnemonic ran, and some program nested calls deep enough
        // (>= 4) to overwrite the oldest return address.
        for m in [
            "NOP", "LDM", "LD", "XCH", "ADD", "SUB", "IAC", "CMA", "CLC", "CMC", "TCC", "FIM",
            "JCN", "JUN", "JMS", "BBL", "CLB", "RAL", "RAR", "TCS",
        ] {
            assert!(
                all.hist.get(m).copied().unwrap_or(0) >= 5,
                "w={w}: {m} {:?}",
                all.hist
            );
        }
        assert!(
            all.max_depth >= 4,
            "w={w}: max call depth {}",
            all.max_depth
        );
    }
}

#[test]
fn flattened_and_hierarchical_mini_cores_agree() {
    // The same wiring through `flatten()` simulates identically.
    let nl = mini_core(8);
    let flat = nl.flatten().unwrap();
    let rom = [0xD5, 0xB2, 0xD7, 0x82, 0x01];
    for n in [&nl, &flat] {
        lockstep(n, 8, &rom, 100).unwrap();
    }
}

#[test]
fn building_twice_gives_identical_netlists_and_json_round_trips() {
    // Determinism (CWE-330 probe) and the JSON round trip (CWE-502 analogue):
    // the same build twice is the same netlist, and writing then re-reading it
    // gives a netlist that simulates identically.
    for w in [8usize, 12] {
        let (a, b) = (mini_core(w), mini_core(w));
        let ja: serde_json::Value = serde_json::from_str(&a.to_json().unwrap()).unwrap();
        let jb: serde_json::Value = serde_json::from_str(&b.to_json().unwrap()).unwrap();
        assert_eq!(ja, jb, "w={w}");
        let back = Netlist::from_json(&a.to_json().unwrap()).unwrap();
        assert_eq!(back, a, "w={w}");
        let rom = [0xD5, 0xB2, 0xD7, 0x82, 0x01];
        lockstep(&back, w as u32, &rom, 100).unwrap();
    }
}
