//! The rules the oracles cannot vote on (spec sections 3, 6, 7 and 9.2), checked on the model
//! alone, plus the refusals. Agreement with the oracles is in `directed.rs`, `lockstep.rs`
//! and `fuzz.rs`.

mod common;

use common::{random_system, Rng};
use cpu_lockstep::{ArchState, Oracle};
use hw_proof::{BvDomain, Concrete};
use ingot4x_isa::concrete::{
    fetch_addresses_scalar, lanes_of, pack_states, step_one, step_outcomes, unpack_states,
    values_of, Case, CoreState, LANES,
};
use ingot4x_isa::env::{system_step, Env, System};
use ingot4x_isa::opcodes::{describe, Class};
use ingot4x_isa::state::{field_widths, State, FIELD_COUNT, FIELD_NAMES};
use ingot4x_isa::step::{output_names, output_widths};
use ingot4x_isa::{Defect, Isa, IsaError, IsaOracle, PcModulo4096, Tag, TEST_PIN_NOT_ASSERTED};

fn isa() -> Isa {
    Isa::new(12).unwrap()
}

/// A random core state with `pc` and stack slots masked to `w`.
fn core(rng: &mut Rng, w: usize) -> CoreState {
    let mut s = random_system(rng).core;
    let m = (1u16 << w) - 1;
    s.arch.pc &= m;
    s.arch.stack.iter_mut().for_each(|v| *v &= m);
    s
}

fn run(i: Isa, state: CoreState, byte0: u8, byte1: u8) -> ingot4x_isa::concrete::Outcome {
    let mut c = Case::new(state, byte0);
    c.byte1 = byte1;
    step_one(&i, &c, None).unwrap()
}

#[test]
fn all_256_bytes_are_classified_and_timed_as_the_opcode_table_says() {
    let mut rng = Rng(11);
    let mut counts = [0usize; 3];
    for byte0 in 0..=0xFFu8 {
        let info = describe(byte0);
        counts[match info.class {
            Class::Instruction => 0,
            Class::Halt => 1,
            Class::Undefined => 2,
        }] += 1;
        let state = core(&mut rng, 12);
        let o = run(isa(), state, byte0, rng.byte());
        assert_eq!(o.consumed, info.length, "{byte0:#04x}");
        assert_eq!(o.clocks, info.clocks, "{byte0:#04x}");
        assert_eq!(o.done_1, info.clocks == 1, "{byte0:#04x}");
        let tag = if info.class == Class::Undefined {
            Tag::UndefinedAsNop
        } else {
            Tag::Executed
        };
        assert_eq!(o.tag, tag, "{byte0:#04x}");
        assert!(o.io.exec);
    }
    // 46 instructions cover 239 bytes; HLT is 1; 16 are undefined.
    assert_eq!(counts, [239, 1, 16]);
}

#[test]
fn an_undefined_byte_changes_only_pc_and_is_tagged() {
    let mut rng = Rng(12);
    for byte0 in (0x02..=0x0Fu8).chain([0xFE, 0xFF]) {
        for _ in 0..8 {
            let state = core(&mut rng, 12);
            let o = run(isa(), state, byte0, rng.byte());
            let mut expected = state;
            expected.arch.pc = (state.arch.pc + 1) & 0xFFF;
            assert_eq!(o.next, expected);
            assert_eq!(o.tag, Tag::UndefinedAsNop);
            assert!(o.io.exec && o.io.cm_ram == 0 && !o.io.cm_rom && !o.io.src_strobe);
        }
    }
}

#[test]
fn disabled_and_halted_steps_are_the_identity() {
    let mut rng = Rng(13);
    for byte0 in 0..=0xFFu8 {
        let mut state = core(&mut rng, 12);
        for (core_en, halted, tag) in [
            (false, false, Tag::Disabled),
            (false, true, Tag::Disabled), // Disabled wins over Halted
            (true, true, Tag::Halted),
        ] {
            state.arch.halted = halted;
            let mut c = Case::new(state, byte0);
            (c.byte1, c.fin_byte, c.rdata) = (rng.byte(), rng.byte(), rng.nibble());
            c.core_en = core_en;
            let o = step_one(&isa(), &c, None).unwrap();
            assert_eq!(o.next, state, "{byte0:#04x}");
            assert_eq!((o.consumed, o.clocks, o.done_1), (0, 1, true));
            assert_eq!(o.tag, tag);
            assert_eq!(o.io, Default::default(), "no command line, strobe or data");
            let (a, b) = fetch_addresses_scalar(&isa(), &state, byte0, core_en, None).unwrap();
            assert_eq!((a, b), (state.arch.pc, state.arch.pc));
        }
    }
}

#[test]
fn hlt_halts_only_when_enabled() {
    let mut state = CoreState::default();
    state.arch.pc = 0x123;
    let on = run(isa(), state, 0x01, 0);
    assert!(on.next.arch.halted);
    assert_eq!((on.next.arch.pc, on.tag), (0x124, Tag::Executed));
    let off = run(isa().with_hlt_enable(false), state, 0x01, 0);
    assert!(!off.next.arch.halted);
    assert_eq!((off.next.arch.pc, off.tag), (0x124, Tag::HltDisabled));
    assert!(isa().hlt_enable() && !isa().with_hlt_enable(false).hlt_enable());
}

/// Spec 6.1: the whole `JCN` condition table, both `TEST` levels.
#[test]
fn jcn_condition_truth_table_including_test_asserted() {
    for c in 0..16u8 {
        for acc in [0u8, 1] {
            for cy in [false, true] {
                for test in [0u8, 1] {
                    let mut state = CoreState::default();
                    state.arch.acc = acc;
                    state.arch.carry = cy;
                    state.arch.pc = 0x200;
                    let mut case = Case::new(state, 0x10 | c);
                    case.byte1 = 0x77;
                    case.test = test;
                    let o = step_one(&isa(), &case, None).unwrap();
                    let any =
                        (c & 4 != 0 && acc == 0) || (c & 2 != 0 && cy) || (c & 1 != 0 && test == 0);
                    let taken = (c & 8 != 0) != any;
                    assert_eq!(
                        o.next.arch.pc,
                        if taken { 0x277 } else { 0x202 },
                        "c={c} acc={acc} cy={cy} test={test}"
                    );
                }
            }
        }
    }
    assert_eq!(TEST_PIN_NOT_ASSERTED, 1);
}

/// Spec 6: the page is that of the address after the instruction.
#[test]
fn page_rules_for_jcn_isz_jin_and_fin() {
    let mut state = CoreState::default();
    state.arch.regs[0] = 0x3;
    state.arch.regs[1] = 0x4;
    state.arch.regs[2] = 0x5;
    state.arch.regs[3] = 0x6;
    for (pc, page1, page2) in [
        (0x0FDu16, 0x000u16, 0x000u16),
        (0x0FE, 0x000, 0x100),
        (0x0FF, 0x100, 0x100),
        (0xFFF, 0x000, 0x000),
    ] {
        state.arch.pc = pc;
        // JCN 8 (always) and ISZ R9 (becomes 1): two bytes, page of pc + 2.
        for byte0 in [0x18u8, 0x79] {
            assert_eq!(run(isa(), state, byte0, 0x42).next.arch.pc, page2 | 0x42);
        }
        // JIN P1: one byte, page of pc + 1.
        assert_eq!(run(isa(), state, 0x33, 0).next.arch.pc, page1 | 0x56);
        // FIN P1 reads from {page(pc+1), R0, R1} and does not move pc except by one.
        let (first, second) = fetch_addresses_scalar(&isa(), &state, 0x32, true, None).unwrap();
        assert_eq!((first, second), (pc, page1 | 0x34));
        // Every other instruction's second fetch is pc + 1.
        let (_, next) = fetch_addresses_scalar(&isa(), &state, 0x18, true, None).unwrap();
        assert_eq!(next, (pc + 1) & 0xFFF);
    }
}

#[test]
fn fin_p0_overwrites_its_own_pointer_using_the_old_one() {
    let mut rom = vec![0u8; 4096];
    rom[0x100] = 0x30; // FIN P0
    rom[0x1AB] = 0x77;
    let mut s = System::reset();
    s.core.arch.pc = 0x100;
    (s.core.arch.regs[0], s.core.arch.regs[1]) = (0xA, 0xB);
    let o = system_step(&isa(), &mut s, &rom, 1, true, None).unwrap();
    assert_eq!(
        (s.core.arch.regs[0], s.core.arch.regs[1], s.core.arch.pc),
        (7, 7, 0x101)
    );
    assert_eq!((o.clocks, o.consumed), (2, 1));
}

#[test]
fn w_8_has_one_page_wraps_and_truncates() {
    let i = Isa::new(8).unwrap();
    let mut state = CoreState::default();
    state.arch.pc = 0xFF;
    assert_eq!(run(i, state, 0x00, 0).next.arch.pc, 0x00, "wrap");
    assert_eq!(
        run(i, state, 0x4A, 0x21).next.arch.pc,
        0x21,
        "JUN truncates"
    );
    assert_eq!(
        run(i, state, 0x18, 0x21).next.arch.pc,
        0x21,
        "JCN has no page"
    );
    (state.arch.regs[0], state.arch.regs[1]) = (0xC, 0xD);
    assert_eq!(run(i, state, 0x31, 0).next.arch.pc, 0xCD, "JIN");
    let (_, fin) = fetch_addresses_scalar(&i, &state, 0x30, true, None).unwrap();
    assert_eq!(fin, 0xCD);
    let pushed = run(i, state, 0x50, 0x10);
    assert_eq!(pushed.next.arch.stack[0], 0x01, "pc + 2 wraps");
    for w in [7usize, 13, 0] {
        assert_eq!(Isa::new(w), Err(IsaError::BadWidth { width: w }));
    }
    for w in 8..=12 {
        assert_eq!(Isa::new(w).unwrap().width(), w);
    }
}

/// Spec 7.3: a three-slot stack, and the "as built" behaviour of the unreachable `sp = 3`.
#[test]
fn stack_wraps_and_sp_3_stays_total() {
    let mut state = CoreState::default();
    state.arch.stack = [0x111, 0x222, 0x333];
    state.arch.pc = 0x040;
    state.arch.stack_ptr = 3;
    let push = run(isa(), state, 0x51, 0x23);
    assert_eq!(push.next.arch.stack, [0x111, 0x222, 0x042]);
    assert_eq!((push.next.arch.stack_ptr, push.next.arch.pc), (0, 0x123));
    let pop = run(isa(), state, 0xC5, 0);
    assert_eq!(
        (pop.next.arch.pc, pop.next.arch.stack_ptr, pop.next.arch.acc),
        (0x222, 2, 5)
    );
    // A fourth push overwrites the oldest slot.
    let mut s = CoreState::default();
    for k in 0..4u8 {
        s = run(isa(), s, 0x50, 0x10 * k).next;
    }
    assert_eq!(s.arch.stack_ptr, 1);
    assert_eq!(s.arch.stack[0], 0x022, "the fourth push landed in slot 0");
}

#[test]
fn dcl_keeps_three_bits_and_dcl_2_does_not_reach_cm_ram() {
    for acc in 0..16u8 {
        let mut state = CoreState::default();
        state.arch.acc = acc;
        assert_eq!(run(isa(), state, 0xFD, 0).next.dcl, acc & 7);
    }
    for dcl in 0..8u8 {
        let state = CoreState {
            dcl,
            ..CoreState::default()
        };
        let o = run(isa(), state, 0xE0, 0);
        assert_eq!(o.io.cm_ram, 1 << (dcl & 3), "dcl = {dcl}");
    }
}

/// Spec 3.1: the `cbus4` request for every byte.
#[test]
fn io_table_for_every_byte() {
    let mut rng = Rng(14);
    for byte0 in 0..=0xFFu8 {
        for _ in 0..4 {
            let state = core(&mut rng, 12);
            let o = run(isa(), state, byte0, rng.byte());
            let (hi, lo) = (byte0 >> 4, byte0 & 0xF);
            let src = hi == 2 && lo & 1 == 1;
            let cm_rom = byte0 == 0xE2 || byte0 == 0xEA;
            let cm_ram = src || (hi == 0xE && ![2, 3, 0xA].contains(&lo));
            let data = (cm_rom || cm_ram) && !src;
            let p = usize::from(lo >> 1);
            let regs = state.arch.regs;
            assert!(o.io.exec);
            assert_eq!(o.io.src_strobe, src, "{byte0:#04x}");
            assert_eq!(o.io.cm_rom, cm_rom, "{byte0:#04x}");
            assert_eq!(
                o.io.cm_ram,
                if cm_ram { 1 << (state.dcl & 3) } else { 0 },
                "{byte0:#04x}"
            );
            assert_eq!(o.io.opa, if data { lo } else { 0 }, "{byte0:#04x}");
            assert_eq!(o.io.wdata, if data { state.arch.acc } else { 0 });
            assert_eq!(
                o.io.src,
                if src {
                    (regs[2 * p] << 4) | regs[2 * p + 1]
                } else {
                    0
                },
                "{byte0:#04x}"
            );
        }
    }
}

/// The examples of spec section 5.5.
#[test]
fn worked_examples_of_the_spec() {
    let go = |acc: u8, cy: bool, reg: (usize, u8), byte0: u8| {
        let mut state = CoreState::default();
        state.arch.acc = acc;
        state.arch.carry = cy;
        state.arch.regs[reg.0] = reg.1;
        let n = run(isa(), state, byte0, 0x10).next;
        (n.arch.acc, n.arch.carry, n.arch.regs[reg.0], n.arch.pc)
    };
    assert_eq!(go(9, true, (3, 8), 0x83), (2, true, 8, 1));
    assert_eq!(go(3, false, (1, 5), 0x91), (14, false, 5, 1));
    assert_eq!(go(12, false, (0, 0), 0xFB), (2, true, 0, 1));
    assert_eq!(go(5, true, (0, 0), 0xFB), (11, true, 0, 1));
    assert_eq!(go(0, true, (0, 0), 0xF8), (15, false, 0, 1));
    assert_eq!(go(6, false, (0, 0), 0xFC), (15, false, 0, 1));
    assert_eq!(
        go(0, false, (4, 15), 0x74),
        (0, false, 0, 2),
        "ISZ zero falls through"
    );
}

/// The environment's reset state, `src` masking and the slave rule.
#[test]
fn environment_rules() {
    let mut env = Env::reset();
    assert_eq!(env, System::reset().env);
    env.set_src(0xE5); // bits 7:6 are dropped (F2)
    assert_eq!(env.src, [0x25; 4]);
    assert_eq!(env.src_address(2), (2, 5));
    // SRC writes nothing: opa = 0 is not decoded as WRM.
    let mut s = System::reset();
    s.env.ram[0][0][0] = 9;
    let rom = [0x21]; // SRC P0 with R0:R1 = 0
    system_step(&isa(), &mut s, &rom, 1, true, None).unwrap();
    assert_eq!(s.env.ram[0][0][0], 9);
    // A disabled step neither reads nor writes.
    s.core.arch.pc = 0;
    let before = s;
    system_step(&isa(), &mut s, &[0xE0], 1, false, None).unwrap();
    assert_eq!(s, before);
    // RDR reads the ROM port back.
    let mut s = System::reset();
    s.env.rom_port = 0xB;
    system_step(&isa(), &mut s, &[0xEA], 1, true, None).unwrap();
    assert_eq!(s.core.arch.acc, 0xB);
}

#[test]
fn the_oracle_refuses_what_no_oracle_votes_on() {
    let mut o = IsaOracle::from_isa(isa().with_hlt_enable(false));
    assert_eq!(o.name(), "ingot4x-isa-w12");
    o.load(&[0x02, 0x01]).unwrap();
    let e = o.step().unwrap_err();
    assert!(e.to_string().contains("0x02"), "{e}");
    let e = o.step().unwrap_err();
    assert!(e.to_string().contains("HltDisabled"), "{e}");
    assert_eq!(
        o.tagged(),
        [(0, 0x02, Tag::UndefinedAsNop), (1, 0x01, Tag::HltDisabled)]
    );
    assert_eq!(o.state().unwrap().pc, 2);
    for _ in 0..40 {
        let _ = o.step_tagged_again();
    }
    o.reset();
    assert!(o.tagged().is_empty());
    let mut o = IsaOracle::new(8).unwrap();
    assert!(o.load(&[0; 257]).is_err());
    assert!(IsaOracle::new(13).is_err());
    o.load(&[0x01]).unwrap();
    o.step().unwrap();
    assert!(o.step().is_err(), "halted");
    // TEST driven low: model-only, `JCN 1` jumps.
    let mut o = IsaOracle::new(12).unwrap();
    o.load(&[0x11, 0x40]).unwrap();
    o.set_test_pin(0);
    o.step().unwrap();
    assert_eq!(o.state().unwrap().pc, 0x40);
    let mut s = *o.system();
    s.core.arch = ArchState::default();
    o.set_system(s);
    assert_eq!(o.state().unwrap().pc, 0);
}

/// Fill the tag list past its bound.
trait Again {
    fn step_tagged_again(&mut self) -> Result<(), ()>;
}

impl Again for IsaOracle {
    fn step_tagged_again(&mut self) -> Result<(), ()> {
        let mut s = *self.system();
        s.core.arch.pc = 0;
        self.set_system(s);
        let r = self.step().map(|_| ()).map_err(|_| ());
        assert!(self.tagged().len() <= ingot4x_isa::oracle::MAX_TAGGED);
        r
    }
}

#[test]
fn lanes_and_many_cases_round_trip() {
    let mut rng = Rng(15);
    let states: Vec<CoreState> = (0..LANES).map(|_| core(&mut rng, 12)).collect();
    let packed = pack_states(&isa(), &states).unwrap();
    assert_eq!(unpack_states(&packed, LANES).unwrap(), states);
    let cases: Vec<Case> = (0..200)
        .map(|_| {
            let mut c = Case::new(core(&mut rng, 12), rng.byte());
            (c.byte1, c.fin_byte, c.rdata) = (rng.byte(), rng.byte(), rng.nibble());
            c
        })
        .collect();
    let batched = step_outcomes(&isa(), &cases, None).unwrap();
    for (c, o) in cases.iter().zip(batched) {
        assert_eq!(step_one(&isa(), c, None).unwrap(), o);
    }
}

#[test]
fn shapes_are_refused_not_panicked_on() {
    let i = isa();
    let mut d = Concrete::new();
    let zero = State::reset(&mut d, 12);
    assert_eq!(zero.fields().len(), FIELD_COUNT);
    assert_eq!(FIELD_NAMES.len(), FIELD_COUNT);
    assert_eq!(
        field_widths(12).iter().sum::<usize>(),
        123,
        "spec section 2"
    );
    assert_eq!(output_names().len(), output_widths(12).len());
    let byte = d.constant(8, 0);
    let nib = d.constant(4, 0);
    let bit = d.constant(1, 1);
    let ok = i.step(&mut d, &zero, &byte, &byte, &byte, &nib, &bit, &bit);
    assert!(ok.is_ok());
    let bad = i.step(&mut d, &zero, &byte, &byte, &byte, &byte, &bit, &bit);
    assert_eq!(
        bad.map(|_| ()).unwrap_err(),
        IsaError::Shape {
            what: "rdata",
            expected: 4,
            got: 8
        }
    );
    assert!(i.fetch_addresses(&mut d, &zero, &nib, &bit).is_err());
    assert!(i.fetch_addresses(&mut d, &zero, &byte, &bit).is_ok());
    // A state of the wrong width for this model.
    let narrow = State::reset(&mut d, 8);
    assert!(i
        .step(&mut d, &narrow, &byte, &byte, &byte, &nib, &bit, &bit)
        .is_err());
    // Wrong register / stack split, and wrong field count.
    let mut split = zero.clone();
    let moved = split.stack.pop().unwrap();
    split.regs.push(moved);
    assert!(matches!(
        split.check_slots(),
        Err(IsaError::SlotCount { what: "regs", .. })
    ));
    assert!(unpack_states(&split, 1).is_err());
    let mut short = zero.clone();
    short.regs.pop();
    assert!(matches!(
        short.check(&d, 12),
        Err(IsaError::FieldCount { .. })
    ));
    assert!(matches!(
        State::from_fields(vec![byte.clone()]),
        Err(IsaError::FieldCount { .. })
    ));
    // Lane limits.
    let states = vec![CoreState::default(); LANES + 1];
    assert!(pack_states(&i, &states).is_err());
    assert!(lanes_of(65, &[0]).is_err());
    assert!(lanes_of(1, &[0; 65]).is_err());
    assert!(values_of(&nib, 65).is_err());
    assert!(values_of(&vec![0u64; 65], 1).is_err());
    assert!(Tag::from_code(5).is_none());
    for t in [
        Tag::Executed,
        Tag::UndefinedAsNop,
        Tag::HltDisabled,
        Tag::Halted,
        Tag::Disabled,
    ] {
        assert_eq!(Tag::from_code(u64::from(t.code())), Some(t));
    }
    // A domain that has already faulted is refused.
    let mut faulted = Concrete::new();
    let a = faulted.constant(1, 0);
    let b = faulted.constant(2, 0);
    let _ = faulted.and(&a, &b);
    let z = State::reset(&mut faulted, 12);
    assert!(matches!(
        i.step(&mut faulted, &z, &byte, &byte, &byte, &nib, &bit, &bit),
        Err(IsaError::Domain(_) | IsaError::Shape { .. })
    ));
    assert!(matches!(
        i.fetch_addresses(&mut faulted, &z, &byte, &bit),
        Err(IsaError::Domain(_) | IsaError::Shape { .. })
    ));
}

#[test]
fn errors_and_defects_have_readable_names() {
    for e in [
        IsaError::BadWidth { width: 7 },
        IsaError::Shape {
            what: "x",
            expected: 1,
            got: 2,
        },
        IsaError::FieldCount {
            expected: 25,
            got: 1,
        },
        IsaError::SlotCount {
            what: "regs",
            expected: 16,
            got: 1,
        },
        IsaError::TooManyLanes { got: 65 },
        IsaError::Domain(hw_proof::DomainFault::TooWide {
            op: "constant",
            width: 1 << 20,
        }),
    ] {
        assert!(!e.to_string().is_empty());
    }
    let labels: std::collections::BTreeSet<&str> = Defect::ALL.iter().map(|d| d.label()).collect();
    assert_eq!(labels.len(), 16);
}

/// Out-of-width scalars are refused, never masked into range.
#[test]
fn out_of_width_scalars_are_refused() {
    let out = |what, got, max| IsaError::OutOfRange { what, got, max };
    let mut case = Case::new(CoreState::default(), 0x19);
    case.test = 2;
    assert_eq!(step_one(&isa(), &case, None), Err(out("test", 2, 1)));
    case.test = 1;
    case.rdata = 16;
    assert_eq!(step_one(&isa(), &case, None), Err(out("rdata", 16, 15)));

    let narrow = Isa::new(8).unwrap();
    type Edit = fn(&mut CoreState);
    let edits: [(Edit, IsaError); 6] = [
        (|s| s.arch.pc = 0x100, out("pc", 0x100, 0xFF)),
        (|s| s.arch.acc = 16, out("acc", 16, 15)),
        (|s| s.arch.regs[7] = 16, out("register", 16, 15)),
        (|s| s.arch.stack[2] = 0x100, out("stack slot", 0x100, 0xFF)),
        (|s| s.arch.stack_ptr = 4, out("sp", 4, 3)),
        (|s| s.dcl = 8, out("dcl", 8, 7)),
    ];
    for (edit, expected) in edits {
        let mut state = CoreState::default();
        edit(&mut state);
        assert_eq!(pack_states(&narrow, &[state]).err(), Some(expected.clone()));
        assert!(!expected.to_string().is_empty());
    }
    // The largest values that do fit are accepted.
    let mut state = CoreState::default();
    (
        state.arch.pc,
        state.arch.acc,
        state.arch.stack_ptr,
        state.dcl,
    ) = (0xFF, 15, 3, 7);
    assert!(pack_states(&narrow, &[state]).is_ok());

    // The oracle and the system model refuse the same way, and leave the machine alone.
    let mut oracle = IsaOracle::new(8).unwrap();
    let mut system = System::reset();
    system.core.arch.pc = 0x105;
    oracle.set_system(system);
    assert!(oracle.step().is_err());
    assert_eq!(*oracle.system(), system);
    let mut oracle = IsaOracle::new(12).unwrap();
    oracle.set_test_pin(2);
    assert!(oracle.step().is_err());
    assert_eq!(*oracle.system(), System::reset());
}

/// An oracle that only reports a chosen `pc`, for the wrapper's bounds.
struct FixedPc(u16);

impl Oracle for FixedPc {
    fn name(&self) -> &str {
        "fixed-pc"
    }
    fn reset(&mut self) {}
    fn load(&mut self, _: &[u8]) -> Result<(), cpu_lockstep::OracleError> {
        Ok(())
    }
    fn step(&mut self) -> Result<cpu_lockstep::Retired, cpu_lockstep::OracleError> {
        Ok(cpu_lockstep::Retired {
            pc_before: self.0,
            mnemonic: "NOP".into(),
        })
    }
    fn state(&self) -> Result<ArchState, cpu_lockstep::OracleError> {
        Ok(ArchState {
            pc: self.0,
            acc: 3,
            ..ArchState::default()
        })
    }
}

#[test]
fn pc_modulo_4096_folds_only_a_single_wrap() {
    for (raw, folded) in [(0, 0), (0xFFF, 0xFFF), (0x1000, 0), (0x1001, 1)] {
        let mut wrapped = PcModulo4096(FixedPc(raw));
        assert_eq!(wrapped.step().unwrap().pc_before, folded);
        let state = wrapped.state().unwrap();
        assert_eq!((state.pc, state.acc), (folded, 3));
    }
    for raw in [0x1002, 0x2000, 0xFFFF] {
        let mut wrapped = PcModulo4096(FixedPc(raw));
        assert!(wrapped.step().is_err(), "{raw:#x}");
        assert!(wrapped.state().is_err(), "{raw:#x}");
    }
}
