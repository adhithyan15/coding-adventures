//! Extended state (ING04 slice C2): RAM, status, ports, `DCL` bank, `SRC` latch.
//!
//! The mutants here are the sabotage controls: each breaks one piece of the
//! state the PF46 tuple does not hold, and the test pins the step and the field
//! at which the harness reports it.

use cpu_lockstep::adapters::{GateLevelOracle, SimulatorOracle};
use cpu_lockstep::ext::{nibble_digest, DOES_NOT_VOTE};
use cpu_lockstep::{
    mutation_sweep, run_lockstep, ArchState, Divergence, ExtFieldSet, ExtState, GateMutable,
    LockstepError, Oracle, OracleError, Retired, SrcLatch, Verdict, EXT_FIELD_COUNT,
    EXT_FIELD_NAMES,
};

// ---------------------------------------------------------------- programs --

/// Write 5 to character 0, then address character 1 and read it back.
///
/// ```text
///   step 1 FIM P0,0x00   2 SRC P0    3 LDM 5     4 WRM   (char 0 <- 5)
///   step 5 FIM P1,0x01   6 SRC P1    7 RDM       8 HLT   (read char 1: 0)
/// ```
const WRITE_A_READ_B: [u8; 11] = [
    0x20, 0x00, 0x21, 0xD5, 0xE0, 0x22, 0x01, 0x23, 0xE9, 0x01, 0x00,
];

/// Write 7 to character 1, then read character 1 back.
///
/// ```text
///   step 1 FIM P0,0x01   2 SRC P0    3 LDM 7     4 WRM   5 CLB   6 RDM   7 HLT
/// ```
const WRITE_B_READ_B: [u8; 8] = [0x20, 0x01, 0x21, 0xD7, 0xE0, 0xF0, 0xE9, 0x01];

/// Every RAM, status, port, `DCL` and `SRC` instruction, on a bank other than 0.
///
/// ```text
///   1 FIM P0,0x25  2 LDM 1   3 DCL      4 SRC P0   5 LDM 9    6 WRM
///   7 WMP          8 LDM 3   9 WRR     10 LDM 4   11 WR0     12 LDM 5
///  13 WR1         14 LDM 6  15 WR2     16 LDM 7   17 WR3     18 CLB
///  19 RDM         20 ADM    21 SBM     22 RDR     23 RD0     24 RD1
///  25 RD2         26 RD3    27 WPM     28 HLT
/// ```
const ALL_MEMORY_OPS: [u8; 29] = [
    0x20, 0x25, 0xD1, 0xFD, 0x21, 0xD9, 0xE0, 0xE1, 0xD3, 0xE2, 0xD4, 0xE4, 0xD5, 0xE5, 0xD6, 0xE6,
    0xD7, 0xE7, 0xF0, 0xE9, 0xEB, 0xE8, 0xEA, 0xEC, 0xED, 0xEE, 0xEF, 0xE3, 0x01,
];

// ----------------------------------------------------------------- mutants --

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    /// The address decoder maps character 1 onto character 0, reads and writes.
    RamAlias,
    /// Only the read path aliases character 1 onto character 0.
    RamReadAlias,
    /// Bank 1 decodes as bank 0.
    BankAlias,
    /// `WMP` drives the neighbouring bank's output port.
    WmpWrongPort,
    /// `WRR` drives RAM output port 0 instead of the ROM port.
    WrrWrongPort,
    /// `WR1` writes status character 2.
    StatusWrongCharacter,
    /// `SRC` latches the wrong character.
    SrcWrongCharacter,
    /// `DCL` selects the wrong bank.
    DclWrongBank,
}

const FAULTS: [Fault; 8] = [
    Fault::RamAlias,
    Fault::RamReadAlias,
    Fault::BankAlias,
    Fault::WmpWrongPort,
    Fault::WrrWrongPort,
    Fault::StatusWrongCharacter,
    Fault::SrcWrongCharacter,
    Fault::DclWrongBank,
];

/// The behavioural simulator with one injected memory-system fault.  State is
/// read through the real adapter; only `step` is corrupted.
struct Faulty {
    inner: SimulatorOracle,
    fault: Option<usize>,
    /// When false, the wrapper votes on nothing: the PF46-only harness.
    votes: bool,
}

impl Faulty {
    fn new(fault: Option<Fault>) -> Self {
        Faulty {
            inner: SimulatorOracle::new(),
            fault: fault.and_then(|f| FAULTS.iter().position(|g| *g == f)),
            votes: true,
        }
    }
}

impl Oracle for Faulty {
    fn name(&self) -> &str {
        "faulty"
    }
    fn reset(&mut self) {
        self.inner.reset();
    }
    fn load(&mut self, program: &[u8]) -> Result<(), OracleError> {
        self.inner.load(program)
    }
    fn state(&self) -> Result<ArchState, OracleError> {
        self.inner.state()
    }
    /// Claims what the wrapped oracle claims, even when `votes` is false: that
    /// is the "forgot to forward `ext_state`" bug.
    fn ext_claims(&self) -> ExtFieldSet {
        self.inner.ext_claims()
    }
    fn ext_state(&self) -> Result<ExtState, OracleError> {
        if self.votes {
            self.inner.ext_state()
        } else {
            Ok(ExtState::NONE)
        }
    }
    fn step(&mut self) -> Result<Retired, OracleError> {
        let Some(fault) = self.fault.map(|i| FAULTS[i]) else {
            return self.inner.step();
        };
        let cpu = self.inner.simulator_mut();
        let byte = cpu.memory.get(cpu.pc).copied().unwrap_or(0);
        let before = cpu.snapshot();
        // Address-decoder faults redirect the selectors for one access.
        let access = matches!(byte, 0xE0 | 0xE4..=0xE9 | 0xEB..=0xEF);
        let read = matches!(byte, 0xE8 | 0xE9 | 0xEB);
        match fault {
            Fault::RamAlias if access && cpu.ram_character == 1 => cpu.ram_character = 0,
            Fault::RamReadAlias if read && cpu.ram_character == 1 => cpu.ram_character = 0,
            Fault::BankAlias if access && cpu.ram_bank == 1 => cpu.ram_bank = 0,
            _ => {}
        }
        let redirected =
            (cpu.ram_bank, cpu.ram_character) != (before.ram_bank, before.ram_character);
        let retired = self.inner.step()?;
        let cpu = self.inner.simulator_mut();
        if redirected {
            cpu.ram_bank = before.ram_bank;
            cpu.ram_character = before.ram_character;
        }
        let bank = before.ram_bank;
        match (fault, byte) {
            (Fault::WmpWrongPort, 0xE1) => {
                cpu.ram_output[bank ^ 1] = cpu.ram_output[bank];
                cpu.ram_output[bank] = before.ram_output[bank];
            }
            (Fault::WrrWrongPort, 0xE2) => {
                cpu.ram_output[0] = cpu.rom_port;
                cpu.rom_port = before.rom_port;
            }
            (Fault::StatusWrongCharacter, 0xE5) => {
                let reg = before.ram_register;
                cpu.ram_status[bank][reg][2] = cpu.ram_status[bank][reg][1];
                cpu.ram_status[bank][reg][1] = before.ram_status[bank][reg][1];
            }
            (Fault::SrcWrongCharacter, b) if b & 0xF1 == 0x21 => cpu.ram_character ^= 1,
            (Fault::DclWrongBank, 0xFD) => cpu.ram_bank ^= 1,
            _ => {}
        }
        Ok(retired)
    }
}

impl GateMutable for Faulty {
    fn mutation_count(&self) -> usize {
        FAULTS.len()
    }
    fn mutation_label(&self, index: usize) -> Option<String> {
        FAULTS.get(index).map(|f| format!("{f:?}"))
    }
    fn set_mutation(&mut self, index: Option<usize>) -> Result<(), OracleError> {
        self.fault = index;
        Ok(())
    }
    fn active_mutation(&self) -> Option<usize> {
        self.fault
    }
}

/// Lock-step the two real oracles plus the mutant; the mutant must be the one
/// odd one out.
fn caught(fault: Fault, program: &[u8]) -> Divergence {
    let mut sim = SimulatorOracle::new();
    let mut gate = GateLevelOracle::new();
    let mut bad = Faulty::new(Some(fault));
    let v = run_lockstep(&mut [&mut sim, &mut gate, &mut bad], program, 100).unwrap();
    let Verdict::Diverged(d) = v else {
        panic!("{fault:?} went unnoticed")
    };
    assert_eq!(d.disagreeing, ["faulty"], "{fault:?}\n{d}");
    d
}

fn names(d: &Divergence) -> Vec<&str> {
    d.fields.iter().map(|f| f.field.as_str()).collect()
}

fn mnemonic(d: &Divergence) -> &str {
    &d.history[0].last.last().unwrap().mnemonic
}

#[test]
fn a_read_path_ram_alias_is_caught_exactly_at_the_read_back() {
    let d = caught(Fault::RamReadAlias, &WRITE_A_READ_B);
    // The storage is right, so nothing differs until character 1 is read.
    assert_eq!((d.step, mnemonic(&d)), (7, "RDM"));
    assert_eq!(names(&d), ["acc"]);
    assert_eq!(d.fields[0].values, ["0", "0", "5"]);
}

#[test]
fn an_aliased_ram_is_caught_no_later_than_its_first_read_back() {
    // The write to character 1 lands in character 0: the digest differs at the
    // WRM (step 4), two instructions before the read-back at step 6.
    let d = caught(Fault::RamAlias, &WRITE_B_READ_B);
    assert_eq!((d.step, mnemonic(&d)), (4, "WRM"));
    assert_eq!(names(&d), ["ram"]);
    // The same decoder fault is invisible while only character 0 is written,
    // and then shows at the read of character 1, the first read-back.
    let d = caught(Fault::RamAlias, &WRITE_A_READ_B);
    assert_eq!((d.step, mnemonic(&d)), (7, "RDM"));
    assert_eq!(names(&d), ["acc"]);
}

#[test]
fn a_bank_alias_is_caught_at_the_first_write_to_the_aliased_bank() {
    let d = caught(Fault::BankAlias, &ALL_MEMORY_OPS);
    assert_eq!((d.step, mnemonic(&d)), (6, "WRM"));
    assert_eq!(names(&d), ["ram"]);
}

#[test]
fn a_wrong_output_port_is_caught_at_the_wmp() {
    let d = caught(Fault::WmpWrongPort, &ALL_MEMORY_OPS);
    assert_eq!((d.step, mnemonic(&d)), (7, "WMP"));
    assert_eq!(names(&d), ["outputs"]);
    assert_eq!(
        d.fields[0].values,
        ["[0, 9, 0, 0]", "[0, 9, 0, 0]", "[9, 0, 0, 0]"]
    );
}

#[test]
fn a_wrr_that_drives_the_wrong_port_is_caught_at_the_wrr() {
    let d = caught(Fault::WrrWrongPort, &ALL_MEMORY_OPS);
    assert_eq!((d.step, mnemonic(&d)), (9, "WRR"));
    assert_eq!(names(&d), ["outputs", "rom_port"]);
}

#[test]
fn a_wrong_status_character_is_caught_at_the_status_write() {
    let d = caught(Fault::StatusWrongCharacter, &ALL_MEMORY_OPS);
    assert_eq!((d.step, mnemonic(&d)), (13, "WR1"));
    assert_eq!(names(&d), ["status"]);
}

#[test]
fn a_wrong_src_latch_is_caught_at_the_src() {
    let d = caught(Fault::SrcWrongCharacter, &ALL_MEMORY_OPS);
    assert_eq!((d.step, mnemonic(&d)), (4, "SRC"));
    assert_eq!(names(&d), ["src"]);
    assert_eq!(d.fields[0].values[2], "reg 2 char 4");
    let text = d.to_string();
    assert!(text.contains("ext ram="), "{text}");
    assert!(text.contains("src=reg 2 char 5"), "{text}");
}

#[test]
fn a_wrong_dcl_bank_is_caught_at_the_dcl() {
    let d = caught(Fault::DclWrongBank, &ALL_MEMORY_OPS);
    assert_eq!((d.step, mnemonic(&d)), (3, "DCL"));
    assert_eq!(names(&d), ["dcl"]);
    assert_eq!(d.fields[0].values, ["1", "1", "0"]);
}

#[test]
fn the_sweep_kills_every_memory_mutant() {
    let mut reference = SimulatorOracle::new();
    let mut mutant = Faulty::new(None);
    let out = mutation_sweep(&mut reference, &mut mutant, &ALL_MEMORY_OPS, 100).unwrap();
    let steps: Vec<_> = out.iter().map(|o| o.first_divergence_step).collect();
    // ALL_MEMORY_OPS only touches character 5, so the two character-1 aliases
    // survive it; their killing programs are tested above.
    let expected = [
        None,
        None,
        Some(6),
        Some(7),
        Some(9),
        Some(13),
        Some(4),
        Some(3),
    ];
    assert_eq!(steps, expected);
    for program in [&WRITE_A_READ_B[..], &WRITE_B_READ_B[..]] {
        let out = mutation_sweep(&mut reference, &mut mutant, program, 100).unwrap();
        assert!(out[0].killed());
    }
}

/// Sabotage control: with the extended state switched off (the PF46 tuple only),
/// the port mutant runs to completion unnoticed.  The new fields are what see it.
#[test]
fn without_the_extended_state_a_wrong_port_goes_unnoticed() {
    let mut sim = SimulatorOracle::new();
    let mut bad = Faulty::new(Some(Fault::WmpWrongPort));
    bad.votes = false;
    let v = run_lockstep(&mut [&mut sim, &mut bad], &ALL_MEMORY_OPS, 100).unwrap();
    let Verdict::Agree(run) = v else {
        panic!("{v:?}")
    };
    assert_eq!(run.ext_compared, [0; EXT_FIELD_COUNT], "and it says so");
    assert_eq!(
        run.require_ext_compared(ExtFieldSet::ALL, 1),
        Err(nothing_compared(1))
    );
}

#[test]
fn both_4004_oracles_vote_on_every_field_and_agree() {
    let mut sim = SimulatorOracle::new();
    let mut gate = GateLevelOracle::new();
    let v = run_lockstep(&mut [&mut sim, &mut gate], &ALL_MEMORY_OPS, 100).unwrap();
    let Verdict::Agree(run) = v else {
        panic!("{v:?}")
    };
    run.require_halted().unwrap();
    run.require_ext_compared(ExtFieldSet::ALL, 29).unwrap();
    assert_eq!(run.steps, 28);
    assert_eq!(run.ext_compared, [29; EXT_FIELD_COUNT]);
    let ext = sim.ext_state().unwrap();
    assert_eq!(ext, gate.ext_state().unwrap());
    assert!(ext.fields().iter().all(Option::is_some));
    assert_eq!(ext.outputs, Some([0, 9, 0, 0]));
    assert_eq!((ext.rom_port, ext.dcl), (Some(3), Some(1)));
    let src = SrcLatch {
        register: 2,
        character: 5,
    };
    assert_eq!(ext.src, Some(src));
    let mut ram = [0u8; 256];
    ram[64 + 2 * 16 + 5] = 9;
    assert_eq!(ext.ram, Some(nibble_digest(ram)));
}

/// Seeded differential fuzz over programs dense in memory and port instructions.
#[test]
fn fuzzed_memory_programs_never_split_the_two_oracles() {
    const BYTES: [u8; 40] = [
        0x20, 0x22, 0x21, 0x23, 0xD0, 0xD1, 0xD2, 0xD3, 0xD9, 0xDF, 0xFD, 0xE0, 0xE1, 0xE2, 0xE3,
        0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xEA, 0xEB, 0xEC, 0xED, 0xEE, 0xEF, 0xF0, 0xF2, 0x60,
        0x61, 0x62, 0x63, 0x80, 0x90, 0xB0, 0xB1, 0xB2, 0xB3, 0xA0,
    ];
    let mut x = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for case in 0..100 {
        let program: Vec<u8> = (0..48)
            .map(|_| BYTES[(next() % BYTES.len() as u64) as usize])
            .collect();
        let mut sim = SimulatorOracle::new();
        let mut gate = GateLevelOracle::new();
        match run_lockstep(&mut [&mut sim, &mut gate], &program, 40).unwrap() {
            Verdict::Agree(run) => {
                run.require_ext_compared(ExtFieldSet::ALL, run.steps + 1)
                    .unwrap();
            }
            Verdict::Diverged(d) => panic!("case {case} {program:02x?}:\n{d}"),
        }
    }
}

// ------------------------------------------------------------------ voting --

/// An oracle that halts at once and reports whatever extended state it is told.
struct Fixed(&'static str, Result<ExtState, OracleError>, bool);

impl Oracle for Fixed {
    fn name(&self) -> &str {
        self.0
    }
    fn reset(&mut self) {
        self.2 = false;
    }
    fn load(&mut self, _: &[u8]) -> Result<(), OracleError> {
        Ok(())
    }
    fn step(&mut self) -> Result<Retired, OracleError> {
        self.2 = true;
        Ok(Retired {
            pc_before: 0,
            mnemonic: "HLT".into(),
        })
    }
    fn state(&self) -> Result<ArchState, OracleError> {
        Ok(ArchState {
            halted: self.2,
            ..ArchState::default()
        })
    }
    fn ext_state(&self) -> Result<ExtState, OracleError> {
        self.1.clone()
    }
}

fn bank(value: u8) -> Result<ExtState, OracleError> {
    Ok(ExtState {
        dcl: Some(value),
        ..ExtState::NONE
    })
}

#[test]
fn a_field_with_one_voter_is_not_compared_and_is_counted_as_such() {
    let mut a = Fixed("a", bank(3), false);
    let mut b = Fixed("b", Ok(ExtState::default()), false);
    let v = run_lockstep(&mut [&mut a, &mut b], &[0x01], 5).unwrap();
    let Verdict::Agree(run) = v else {
        panic!("{v:?}")
    };
    assert_eq!(run.ext_compared, [0; EXT_FIELD_COUNT]);
    assert_eq!(
        run.require_ext_compared(ExtFieldSet::ALL, 1),
        Err(nothing_compared(1))
    );
}

/// The error for a run in which none of the six fields was ever compared.
fn nothing_compared(required: u64) -> LockstepError {
    LockstepError::ExtNotCompared {
        required,
        fields: EXT_FIELD_NAMES.iter().map(|&name| (name, 0)).collect(),
    }
}

#[test]
fn require_ext_compared_names_only_the_short_fields() {
    let mut a = Fixed("a", bank(3), false);
    let mut b = Fixed("b", bank(3), false);
    let run = run_lockstep(&mut [&mut a, &mut b], &[0x01], 5)
        .unwrap()
        .into_agreement()
        .unwrap();
    // Power-on row plus HLT: two comparisons of `dcl`, none of anything else.
    assert!(run.require_ext_compared(ExtFieldSet::DCL, 2).is_ok());
    assert!(run.require_ext_compared(ExtFieldSet::EMPTY, 100).is_ok());
    let e = run
        .require_ext_compared(ExtFieldSet::DCL | ExtFieldSet::RAM, 3)
        .unwrap_err();
    assert_eq!(
        e,
        LockstepError::ExtNotCompared {
            required: 3,
            fields: vec![("ram", 0), ("dcl", 2)],
        }
    );
    assert_eq!(
        e.to_string(),
        "extended state compared fewer than 3 times: ram (0) dcl (2)"
    );
    // A minimum of 0 cannot make the check vacuous.
    assert_eq!(
        run.require_ext_compared(ExtFieldSet::SRC, 0),
        Err(LockstepError::ExtNotCompared {
            required: 1,
            fields: vec![("src", 0)],
        })
    );
    assert!(!ExtFieldSet::ALL.contains_index(EXT_FIELD_COUNT));
    assert!(ExtFieldSet::EMPTY.is_empty() && !ExtFieldSet::ALL.is_empty());
    let ports = ExtFieldSet::OUTPUTS | ExtFieldSet::ROM_PORT;
    assert_eq!(ports.names(), ["outputs", "rom_port"]);
    assert_eq!(ports & ExtFieldSet::ALL, ports);
    assert_eq!(ports & ExtFieldSet::STATUS, ExtFieldSet::default());
}

/// A mutable oracle that claims the state but does not deliver it is refused
/// before any mutant runs, and left healthy.
#[test]
fn a_sweep_refuses_a_baseline_that_compared_no_claimed_state() {
    let mut reference = SimulatorOracle::new();
    let mut mutant = Faulty::new(None);
    mutant.votes = false;
    let e = mutation_sweep(&mut reference, &mut mutant, &ALL_MEMORY_OPS, 100).unwrap_err();
    assert_eq!(e, nothing_compared(29));
    assert_eq!(mutant.active_mutation(), None);
}

#[test]
fn only_voters_are_compared_and_a_non_voter_is_never_the_odd_one_out() {
    // Two non-voters outnumber the voters, and must not win the plurality.
    let mut a = Fixed("silent-1", Ok(ExtState::NONE), false);
    let mut b = Fixed("silent-2", Ok(ExtState::NONE), false);
    let mut c = Fixed("c", bank(1), false);
    let mut d = Fixed("d", bank(2), false);
    let v = run_lockstep(&mut [&mut a, &mut b, &mut c, &mut d], &[0x01], 5).unwrap();
    let Verdict::Diverged(found) = v else {
        panic!("{v:?}")
    };
    assert_eq!(found.step, 0);
    assert_eq!(found.disagreeing, ["d"]);
    assert_eq!(names(&found), ["dcl"]);
    assert_eq!(
        found.fields[0].values,
        [DOES_NOT_VOTE, DOES_NOT_VOTE, "1", "2"]
    );
    assert_eq!(EXT_FIELD_NAMES[4], "dcl");
}

#[test]
fn a_failing_ext_state_is_an_error_that_names_the_oracle() {
    let mut a = Fixed("a", bank(0), false);
    let mut b = Fixed("b", Err(OracleError::new("no\nRAM")), false);
    let e = run_lockstep(&mut [&mut a, &mut b], &[0x01], 5).unwrap_err();
    assert_eq!(
        e,
        LockstepError::State {
            oracle: "b".into(),
            message: "no RAM".into()
        }
    );
}
