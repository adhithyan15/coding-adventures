//! The state-randomised differential fuzz of ISA-ingot4x-step-model section 10 (ING04 10.3.1):
//! behavioural oracle, gate-level oracle and system model on random ROMs from random machine
//! states.
//!
//! ```text
//!   case (ROM[4096], core state, RAM/port state, step limit 256)
//!        |                 |                  |
//!        v                 v                  v
//!   intel4004-simulator  intel4004-gatelevel  core + lock-step environment
//!        +-------- every step: full snapshots, pc modulo 2^12 --------+
//! ```
//!
//! A run ends at the step limit, at `HLT`, at an undefined byte (both oracles must refuse with
//! `UnknownOpcode` and leave their state alone) or where no oracle votes (a two-byte
//! instruction at `0xFFF`: the model's step is then checked against the spec's rule). A step
//! on which only one oracle can vote is counted as such and never reported as agreement.
//!
//! **Vacuity guards** fail the run if any counter that shows the fuzz exercised something is
//! zero; **sensitivity controls** plant each `Defect` and require the same fuzz to report a
//! divergence at the first affected instruction.
//!
//! Environment variables (all optional):
//!
//! | variable | effect |
//! |---|---|
//! | `INGOT4X_FUZZ_CASES` | number of cases (512 to 1,000,000; smaller values are raised to 512) |
//! | `INGOT4X_FUZZ_UNBOUNDED` | `1` allows more than 1,000,000 cases |
//! | `INGOT4X_FUZZ_SEED` | the seed (decimal or `0x` hex) |
//! | `INGOT4X_FUZZ_CASE` | replay one case only, below the case count (see the replay rule below) |
//!
//! **Replay rule:** a replayed case (vacuity guards skipped) must either agree on at least one
//! step, or end on a checked refusal: an undefined byte or a two-byte instruction at `0xFFF`.
//! A case that ends at the step limit with no agreed step is refused.

mod common;

use common::{random_system, Gate, Rng, Sim, Snap, ROM_BYTES};
use ingot4x_isa::env::{system_step, System};
use ingot4x_isa::opcodes::{describe, Class};
use ingot4x_isa::{Defect, Isa, Tag, TEST_PIN_NOT_ASSERTED};
use intel4004_simulator::Intel4004Error;

/// The default, fixed CI seed.
const SEED: u64 = 0x1_4004_0001;
/// The floor of the spec (and the CI size).
const CASES: u64 = 512;
/// The ceiling on `INGOT4X_FUZZ_CASES` without `INGOT4X_FUZZ_UNBOUNDED=1`.
const MAX_CASES: u64 = 1_000_000;
/// One step limit for all three machines.
const STEP_LIMIT: u32 = 256;
/// The page-end offsets a `JCN`, `ISZ`, `JIN` or `FIN` is planted at.
const OFFSETS: [u16; 4] = [0xFD, 0xFE, 0xFF, 0x00];
/// The instructions whose page rule is under test, in the planting order.
const PAGED: [&str; 4] = ["JCN", "ISZ", "JIN", "FIN"];

// --------------------------------------------------------------------------- the case --

struct FuzzCase {
    rom: Vec<u8>,
    system: System,
}

/// The case number `index` of `seed`: a pure function, so one case can be replayed.
fn make_case(seed: u64, index: u64) -> FuzzCase {
    let mut rng = Rng(seed ^ index.wrapping_mul(0x2545_F491_4F6C_DD1D));
    rng.next();
    // Random ROM, with HLT and the undefined bytes down-weighted so runs do not end early.
    let mut rom = vec![0u8; ROM_BYTES];
    for byte in &mut rom {
        loop {
            *byte = rng.byte();
            if describe(*byte).class == Class::Instruction || rng.below(16) == 0 {
                break;
            }
        }
    }
    let mut system = random_system(&mut rng);
    // Most cases start on a page end; some at the very top of the address space.
    let page = (rng.below(16) as u16) << 8;
    system.core.arch.pc = match rng.below(16) {
        0..=9 => page | OFFSETS[rng.below(4) as usize],
        10 => 0x0FFE,
        11 => 0x0FFF,
        _ => (rng.next() & 0xFFF) as u16,
    };
    // Every other case plants a paged instruction at a page-end pc; the choice cycles through
    // all 16 (instruction, offset) pairs, so the counters do not depend on luck.
    if index.is_multiple_of(2) {
        let k = (index / 2) % 16;
        let (which, offset) = ((k % 4) as usize, OFFSETS[(k / 4) as usize]);
        // One in four of these is on the last page.
        let page = if rng.below(4) == 0 { 0x0F00 } else { page };
        let pc = page | offset;
        system.core.arch.pc = pc;
        let low = rng.nibble();
        rom[usize::from(pc)] = match PAGED[which] {
            "JCN" => 0x10 | low,
            "ISZ" => 0x70 | low,
            "JIN" => 0x30 | (low | 1),
            _ => 0x30 | (low & !1),
        };
    }
    // Some cases nest four calls before returning, so the 3-slot stack wraps.
    if index % 16 == 1 {
        let start = 0x0200u16;
        system.core.arch.pc = start;
        for level in 0..4u16 {
            let at = usize::from(start + 4 * level);
            let target = start + 4 * (level + 1);
            rom[at] = 0x50 | (target >> 8) as u8;
            rom[at + 1] = (target & 0xFF) as u8;
        }
        for k in 0..4usize {
            rom[usize::from(start) + 16 + k] = 0xC0 | rng.nibble();
        }
    }
    FuzzCase { rom, system }
}

// ----------------------------------------------------------------------------- counters --

#[derive(Clone, Debug)]
struct Counters {
    /// Steps on which both oracles voted and all three agreed, per first byte.
    voted: [u64; 256],
    /// [instruction][offset]: paged instructions executed at a page end with both voting.
    page_end: [[u64; 4]; 4],
    /// `BBL` after at least four unmatched `JMS` in the case (the oldest slot was lost).
    bbl_wrapped: u64,
    /// Per bank: main-RAM writes that changed a cell / status writes that changed one.
    changed_main: [u64; 4],
    changed_status: [u64; 4],
    /// Per bank: reads of a main / status cell written earlier in the same case.
    reread_main: [u64; 4],
    reread_status: [u64; 4],
    /// Instructions ending at 0xFFF, voted by both.
    ends_at_fff: u64,
    /// Steps judged by one oracle only (the behavioural one can no longer fetch).
    single_oracle_steps: u64,
    /// Two-byte instructions at 0xFFF: the oracles refuse, only the model runs them.
    model_only_refusals: u64,
    /// Cases on which at least one oracle voted at least once.
    admitted: u64,
    /// Steps on which all three agreed with both oracles voting.
    agreed_steps: u64,
    undefined_ends: u64,
    halt_ends: u64,
    limit_ends: u64,
}

impl Counters {
    fn new() -> Counters {
        Counters {
            voted: [0; 256],
            page_end: [[0; 4]; 4],
            bbl_wrapped: 0,
            changed_main: [0; 4],
            changed_status: [0; 4],
            reread_main: [0; 4],
            reread_status: [0; 4],
            ends_at_fff: 0,
            single_oracle_steps: 0,
            model_only_refusals: 0,
            admitted: 0,
            agreed_steps: 0,
            undefined_ends: 0,
            halt_ends: 0,
            limit_ends: 0,
        }
    }

    fn merge(&mut self, o: &Counters) {
        let add = |a: &mut [u64], b: &[u64]| a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
        add(&mut self.voted, &o.voted);
        add(self.page_end.as_flattened_mut(), o.page_end.as_flattened());
        add(&mut self.changed_main, &o.changed_main);
        add(&mut self.changed_status, &o.changed_status);
        add(&mut self.reread_main, &o.reread_main);
        add(&mut self.reread_status, &o.reread_status);
        self.bbl_wrapped += o.bbl_wrapped;
        self.ends_at_fff += o.ends_at_fff;
        self.single_oracle_steps += o.single_oracle_steps;
        self.model_only_refusals += o.model_only_refusals;
        self.admitted += o.admitted;
        self.agreed_steps += o.agreed_steps;
        self.undefined_ends += o.undefined_ends;
        self.halt_ends += o.halt_ends;
        self.limit_ends += o.limit_ends;
    }

    /// The counters that are zero and must not be (empty means the run was not vacuous).
    fn vacuous(&self) -> Vec<String> {
        let mut out = Vec::new();
        for b in 0..=0xFFu8 {
            if describe(b).class != Class::Undefined && self.voted[usize::from(b)] == 0 {
                out.push(format!("byte {b:#04x} never voted on by both oracles"));
            }
        }
        for (i, name) in PAGED.iter().enumerate() {
            for (j, offset) in OFFSETS.iter().enumerate() {
                if self.page_end[i][j] == 0 {
                    out.push(format!("{name} never at page offset {offset:#04x}"));
                }
            }
        }
        for bank in 0..4 {
            for (name, n) in [
                ("changing main write", self.changed_main[bank]),
                ("changing status write", self.changed_status[bank]),
                ("main re-read", self.reread_main[bank]),
                ("status re-read", self.reread_status[bank]),
            ] {
                if n == 0 {
                    out.push(format!("no {name} in bank {bank}"));
                }
            }
        }
        for (name, n) in [
            ("BBL on a wrapped stack", self.bbl_wrapped),
            ("instruction ending at 0xFFF", self.ends_at_fff),
            ("single-oracle step", self.single_oracle_steps),
            ("model-only refusal", self.model_only_refusals),
            ("admitted case", self.admitted),
        ] {
            if n == 0 {
                out.push(format!("no {name}"));
            }
        }
        out
    }
}

// ------------------------------------------------------------- the model-only wrap rule --

/// What spec sections 5 and 9.1 say a two-byte instruction at `0xFFF` does: no oracle can
/// vote on it, so the rule is restated here. The second byte is `ROM[(0xFFF + 1) mod 4096]`,
/// and "the page of pc + 2" is page 0.
fn wrapped_two_byte(before: System, byte0: u8, byte1: u8) -> System {
    let mut s = before;
    let a = &mut s.core.arch;
    let low = byte0 & 0xF;
    let (absolute, in_page_0) = (u16::from(low) << 8 | u16::from(byte1), u16::from(byte1));
    let next = 0x001; // (0xFFF + 2) mod 4096
    match describe(byte0).mnemonic {
        "JCN" => {
            // TEST is not asserted here, so bit 0 contributes nothing.
            let any = (low & 4 != 0 && a.acc == 0) || (low & 2 != 0 && a.carry);
            a.pc = if (low & 8 != 0) != any {
                in_page_0
            } else {
                next
            };
        }
        "FIM" => {
            a.regs[usize::from(low & !1)] = byte1 >> 4;
            a.regs[usize::from(low | 1)] = byte1 & 0xF;
            a.pc = next;
        }
        "JUN" => a.pc = absolute,
        "JMS" => {
            a.stack[usize::from(a.stack_ptr)] = next;
            a.stack_ptr = (a.stack_ptr + 1) % 3;
            a.pc = absolute;
        }
        "ISZ" => {
            let r = &mut a.regs[usize::from(low)];
            *r = (*r + 1) & 0xF;
            a.pc = if *r != 0 { in_page_0 } else { next };
        }
        other => panic!("{other} is not a two-byte instruction"),
    }
    s
}

/// One healthy model step of a two-byte instruction at `0xFFF`, checked against the rule.
fn check_wrapped_step(isa: &Isa, before: System, rom: &[u8]) -> Result<(), String> {
    let byte0 = rom[0x0FFF];
    let mut model = before;
    let out = system_step(isa, &mut model, rom, TEST_PIN_NOT_ASSERTED, true, None)
        .map_err(|e| e.to_string())?;
    let expected = wrapped_two_byte(before, byte0, rom[0]);
    if model == expected && out.tag == Tag::Executed && out.consumed == 2 {
        Ok(())
    } else {
        Err(format!(
            "model at 0xFFF on {byte0:#04x}: {:?} consumed {}, core {:?}, rule {:?}",
            out.tag, out.consumed, model.core, expected.core
        ))
    }
}

// --------------------------------------------------------------------------- one case --

struct Machines {
    sim: Sim,
    gate: Gate,
}

impl Machines {
    fn new() -> Machines {
        Machines {
            sim: Sim::new(),
            gate: Gate::new(),
        }
    }
}

/// Why a run stopped with a complaint.
#[derive(Debug)]
struct Failure {
    step: u32,
    message: String,
}

/// Where a planted defect showed.
#[derive(Debug, Clone, Copy)]
struct Detection {
    /// The first step at which the mutant's compared state differs from the healthy model's.
    affected: u32,
    /// The first step at which an oracle disagrees with the mutant.
    detected: u32,
}

/// Run one case in lock step. With `defect`, the model under test is the mutant and a healthy
/// model runs beside it to find the first affected step.
fn run_case(
    m: &mut Machines,
    case: &FuzzCase,
    defect: Option<Defect>,
    c: &mut Counters,
) -> Result<Option<Detection>, Failure> {
    let isa = Isa::new(12).expect("W = 12");
    let rom = &case.rom[..];
    let mut model = case.system;
    let mut healthy = case.system;
    m.sim.load_rom(rom);
    m.gate.load_rom(rom);
    m.sim.seed(&case.system);
    m.gate.seed(&case.system);
    let mut sim_live = true;
    let mut unmatched_calls = 0u32;
    let mut written_main = [[[false; 16]; 4]; 4];
    let mut written_status = [[[false; 4]; 4]; 4];
    let mut affected = None;
    let fail = |step: u32, message: String| Failure { step, message };

    for step in 1..=STEP_LIMIT {
        let pc = model.core.arch.pc;
        let byte0 = rom[usize::from(pc)];
        let info = describe(byte0);

        // The behavioural oracle cannot fetch past 0xFFF: from then on it does not vote.
        if sim_live && m.sim.cpu.pc >= ROM_BYTES {
            let before = m.sim.snap();
            match m.sim.step() {
                Err(Intel4004Error::AddressOutOfRange { .. }) if m.sim.snap() == before => {}
                other => return Err(fail(step, format!("sim at 0x1000 gave {other:?}"))),
            }
            sim_live = false;
        }

        // A two-byte instruction at 0xFFF: both oracles refuse it, only the model runs it.
        if info.length == 2 && pc == 0x0FFF {
            let gate_before = m.gate.snap();
            let g = m.gate.step();
            let gate_ok = matches!(g, Err(Intel4004Error::TruncatedInstruction { .. }))
                && m.gate.snap() == gate_before;
            let sim_ok = !sim_live
                || matches!(
                    m.sim.step(),
                    Err(Intel4004Error::TruncatedInstruction { .. })
                );
            if !(gate_ok && sim_ok) {
                return Err(fail(step, format!("oracles at truncated 0xFFF: {g:?}")));
            }
            // No oracle can vote, so a mutant cannot be detected here; the healthy model is
            // checked against the spec's rule.
            if defect.is_none() {
                check_wrapped_step(&isa, model, rom).map_err(|e| fail(step, e))?;
            }
            c.model_only_refusals += 1;
            return Ok(None);
        }

        let before = model;
        let out = system_step(&isa, &mut model, rom, TEST_PIN_NOT_ASSERTED, true, defect)
            .map_err(|e| fail(step, e.to_string()))?;
        if defect.is_some() {
            system_step(&isa, &mut healthy, rom, TEST_PIN_NOT_ASSERTED, true, None)
                .map_err(|e| fail(step, e.to_string()))?;
            if affected.is_none() && Snap::of_model(&healthy) != Snap::of_model(&model) {
                affected = Some(step);
            }
        }

        if info.class == Class::Undefined {
            let gate_before = m.gate.snap();
            let g = m.gate.step();
            let mut ok = matches!(g, Err(Intel4004Error::UnknownOpcode { .. }))
                && m.gate.snap() == gate_before;
            if sim_live {
                let sim_before = m.sim.snap();
                ok &= matches!(m.sim.step(), Err(Intel4004Error::UnknownOpcode { .. }))
                    && m.sim.snap() == sim_before;
            }
            // The model's only change is pc + 1, and it says so in the tag.
            let mut expected = before;
            expected.core.arch.pc = (pc + 1) & 0xFFF;
            ok &= model == expected && out.tag == Tag::UndefinedAsNop;
            if !ok {
                return Err(fail(step, format!("undefined byte {byte0:#04x}: {g:?}")));
            }
            c.undefined_ends += 1;
            c.admitted += u64::from(step == 1);
            return Ok(None);
        }

        if let Err(e) = m.gate.step() {
            return Err(fail(step, format!("gate-level refused {byte0:#04x}: {e}")));
        }
        if sim_live {
            if let Err(e) = m.sim.step() {
                return Err(fail(step, format!("behavioural refused {byte0:#04x}: {e}")));
            }
        }
        if step == 1 {
            c.admitted += 1;
        }

        let mine = Snap::of_model(&model);
        let gate = m.gate.snap();
        let sim = sim_live.then(|| m.sim.snap());
        if let Some(sim) = &sim {
            // ING04 10.5: the oracles disagreeing with each other is its own finding.
            if *sim != gate {
                return Err(fail(
                    step,
                    format!(
                        "FINDING: the oracles disagree on {byte0:#04x} at {pc:#05x} in {:?}",
                        sim.diff(&gate)
                    ),
                ));
            }
        }
        if mine != gate {
            if let (Some(_), Some(affected)) = (defect, affected) {
                return Ok(Some(Detection {
                    affected,
                    detected: step,
                }));
            }
            return Err(fail(
                step,
                format!(
                    "model differs from the oracles on {byte0:#04x} ({}) at {pc:#05x}: {:?}\nmodel {mine:?}\ngate  {gate:?}",
                    info.mnemonic,
                    mine.diff(&gate)
                ),
            ));
        }
        if affected.is_some() {
            return Err(fail(
                step,
                "the mutant differs from the healthy model, but no oracle noticed".into(),
            ));
        }

        // --- counters -------------------------------------------------------------------
        let both = sim.is_some();
        if both {
            c.voted[usize::from(byte0)] += 1;
            c.agreed_steps += 1;
            if usize::from(pc) + usize::from(info.length) == ROM_BYTES {
                c.ends_at_fff += 1;
            }
            if let Some(i) = PAGED.iter().position(|&n| n == info.mnemonic) {
                if let Some(j) = OFFSETS.iter().position(|&o| o == pc & 0xFF) {
                    c.page_end[i][j] += 1;
                }
            }
        } else {
            c.single_oracle_steps += 1;
        }
        match info.mnemonic {
            "JMS" => unmatched_calls += 1,
            "BBL" => {
                c.bbl_wrapped += u64::from(unmatched_calls >= 4);
                unmatched_calls = unmatched_calls.saturating_sub(1);
            }
            _ => {}
        }
        if both && out.io.exec && !out.io.src_strobe && out.io.cm_ram != 0 {
            let bank = out.io.cm_ram.trailing_zeros() as usize;
            let (r, ch) = before.env.src_address(before.core.dcl);
            let (r, ch) = (usize::from(r), usize::from(ch));
            match out.io.opa {
                0x0 => {
                    written_main[bank][r][ch] = true;
                    c.changed_main[bank] +=
                        u64::from(before.env.ram[bank][r][ch] != model.env.ram[bank][r][ch]);
                }
                0x4..=0x7 => {
                    let k = usize::from(out.io.opa - 4);
                    written_status[bank][r][k] = true;
                    c.changed_status[bank] +=
                        u64::from(before.env.status[bank][r][k] != model.env.status[bank][r][k]);
                }
                0x8 | 0x9 | 0xB => c.reread_main[bank] += u64::from(written_main[bank][r][ch]),
                0xC..=0xF => {
                    let k = usize::from(out.io.opa - 0xC);
                    c.reread_status[bank] += u64::from(written_status[bank][r][k]);
                }
                _ => {}
            }
        }
        if model.core.arch.halted {
            c.halt_ends += 1;
            return Ok(None);
        }
    }
    c.limit_ends += 1;
    Ok(None)
}

// ------------------------------------------------------------------------------ driver --

fn env_number(name: &str) -> Option<u64> {
    let text = std::env::var(name).ok()?;
    let parsed = match text.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16),
        None => text.parse(),
    };
    Some(parsed.unwrap_or_else(|_| panic!("{name} is not a number: {text:?}")))
}

fn threads() -> u64 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as u64)
}

/// The case numbers to run. Pure, so the refusals are testable without the environment.
fn case_range(
    replay: Option<u64>,
    requested: Option<u64>,
    unbounded: bool,
) -> Result<std::ops::Range<u64>, String> {
    let cases = requested.unwrap_or(CASES).max(CASES);
    if cases > MAX_CASES && !unbounded {
        return Err(format!(
            "INGOT4X_FUZZ_CASES={cases} is over {MAX_CASES}; set INGOT4X_FUZZ_UNBOUNDED=1 to allow it"
        ));
    }
    let Some(index) = replay else {
        return Ok(0..cases);
    };
    match index.checked_add(1) {
        Some(end) if index < cases => Ok(index..end),
        _ => Err(format!(
            "INGOT4X_FUZZ_CASE={index} is not below the case count {cases} (see INGOT4X_FUZZ_CASES)"
        )),
    }
}

#[test]
fn the_case_range_refuses_empty_and_oversized_requests() {
    assert_eq!(case_range(None, None, false), Ok(0..CASES));
    assert_eq!(case_range(None, Some(3), false), Ok(0..CASES));
    assert_eq!(case_range(None, Some(MAX_CASES), false), Ok(0..MAX_CASES));
    assert!(case_range(None, Some(MAX_CASES + 1), false).is_err());
    assert_eq!(
        case_range(None, Some(MAX_CASES + 1), true),
        Ok(0..MAX_CASES + 1)
    );
    assert_eq!(case_range(Some(CASES - 1), None, false), Ok(511..512));
    assert_eq!(case_range(Some(700), Some(1000), false), Ok(700..701));
    assert!(case_range(Some(CASES), None, false).is_err());
    assert!(case_range(Some(u64::MAX), None, false).is_err());
    assert!(case_range(Some(u64::MAX), Some(u64::MAX), true).is_err());
}

/// Every two-byte first byte at `0xFFF`, from several random states: the fuzz meets only a
/// few of them.
#[test]
fn two_byte_instructions_at_0xfff_follow_the_spec() {
    let isa = Isa::new(12).expect("W = 12");
    let mut rng = Rng(SEED);
    let mut rom = vec![0u8; ROM_BYTES];
    let mut covered = 0;
    for byte0 in (0..=0xFFu8).filter(|&b| describe(b).length == 2) {
        covered += 1;
        for k in 0..8 {
            let mut system = random_system(&mut rng);
            system.core.arch.pc = 0x0FFF;
            // Make the taken and fall-through sides of JCN and ISZ both occur.
            if k % 2 == 0 {
                system.core.arch.acc = 0;
                system.core.arch.regs[usize::from(byte0 & 0xF)] = 0xF;
            }
            rom[0x0FFF] = byte0;
            rom[0] = rng.byte();
            check_wrapped_step(&isa, system, &rom).unwrap();
        }
    }
    // JCN 16, FIM 8, JUN 16, JMS 16, ISZ 16.
    assert_eq!(covered, 72);
}

#[test]
fn state_randomised_differential_fuzz() {
    let seed = env_number("INGOT4X_FUZZ_SEED").unwrap_or(SEED);
    let replay = env_number("INGOT4X_FUZZ_CASE");
    let requested = env_number("INGOT4X_FUZZ_CASES");
    let unbounded = std::env::var("INGOT4X_FUZZ_UNBOUNDED").is_ok_and(|v| v == "1");
    let range = case_range(replay, requested, unbounded).unwrap_or_else(|e| panic!("{e}"));
    let count = range
        .end
        .checked_sub(range.start)
        .expect("a range runs forwards");
    let started = std::time::Instant::now();
    let workers = threads();
    let (total, failures) = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|w| {
                let range = range.clone();
                scope.spawn(move || {
                    let mut machines = Machines::new();
                    let mut counters = Counters::new();
                    let mut failures = Vec::new();
                    for index in range.skip(w as usize).step_by(workers as usize) {
                        let case = make_case(seed, index);
                        if let Err(f) = run_case(&mut machines, &case, None, &mut counters) {
                            failures.push((index, f));
                            break;
                        }
                    }
                    (counters, failures)
                })
            })
            .collect();
        let mut total = Counters::new();
        let mut failures = Vec::new();
        for handle in handles {
            let (counters, f) = handle.join().expect("a fuzz worker panicked");
            total.merge(&counters);
            failures.extend(f);
        }
        (total, failures)
    });
    if let Some((index, f)) = failures.iter().min_by_key(|(i, _)| *i) {
        panic!(
            "fuzz failed: seed {seed:#x} case {index} step {}: {}\nreplay with INGOT4X_FUZZ_SEED={seed:#x} INGOT4X_FUZZ_CASE={index}{}",
            f.step,
            f.message,
            // A case past the default count is only reachable with the same count.
            requested.map_or(String::new(), |n| format!(" INGOT4X_FUZZ_CASES={n}"))
        );
    }
    println!(
        "fuzz: seed {seed:#x}, {} cases, {:?}; steps agreed by both oracles {}, single-oracle {}, model-only refusals {}, admitted cases {}, ends: halt {} undefined {} limit {}; 0xFFF endings {}, wrapped-stack BBL {}; changing writes main {:?} status {:?}; re-reads main {:?} status {:?}; page ends {:?}; min votes per byte {}",
        count,
        started.elapsed(),
        total.agreed_steps,
        total.single_oracle_steps,
        total.model_only_refusals,
        total.admitted,
        total.halt_ends,
        total.undefined_ends,
        total.limit_ends,
        total.ends_at_fff,
        total.bbl_wrapped,
        total.changed_main,
        total.changed_status,
        total.reread_main,
        total.reread_status,
        total.page_end,
        (0..=0xFFu8)
            .filter(|&b| describe(b).class != Class::Undefined)
            .map(|b| total.voted[usize::from(b)])
            .min()
            .unwrap_or(0),
    );
    if replay.is_some() {
        assert!(
            total.agreed_steps > 0 || total.undefined_ends + total.model_only_refusals == 1,
            "the replayed case did no checked work: {total:?}"
        );
        println!("replay of one case: vacuity guards skipped");
        return;
    }
    let vacuous = total.vacuous();
    assert!(vacuous.is_empty(), "the fuzz was vacuous: {vacuous:#?}");
}

/// Every `Defect` is reported by the same fuzz, at the first affected instruction.
#[test]
fn every_defect_is_caught_at_the_first_affected_instruction() {
    let seed = SEED;
    let results = std::thread::scope(|scope| {
        let handles: Vec<_> = Defect::ALL
            .chunks(Defect::ALL.len().div_ceil(threads() as usize))
            .map(|chunk| {
                scope.spawn(move || {
                    let mut machines = Machines::new();
                    chunk
                        .iter()
                        .map(|&defect| {
                            let mut scratch = Counters::new();
                            let found = (0..CASES).find_map(|index| {
                                let case = make_case(seed, index);
                                run_case(&mut machines, &case, Some(defect), &mut scratch)
                                    .unwrap_or_else(|f| {
                                        panic!(
                                            "{}: case {index} step {}: {}",
                                            defect.label(),
                                            f.step,
                                            f.message
                                        )
                                    })
                                    .map(|d| (index, d))
                            });
                            (defect, found)
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("a worker panicked"))
            .collect::<Vec<_>>()
    });
    for (defect, found) in results {
        let (index, d) = found.unwrap_or_else(|| panic!("{} was not caught", defect.label()));
        println!(
            "defect {:<24} case {index:<4} first affected step {:<3} caught at step {}",
            defect.label(),
            d.affected,
            d.detected
        );
        assert_eq!(d.affected, d.detected, "{}", defect.label());
    }
}
