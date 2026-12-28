//! # The Ingot-4 claim (VER04y 11 and 13, slice 7)
//!
//! `code/specs/hardware/ingot4-isa.warrant` holds two machines and one claim:
//!
//! ```text
//!   Ingot4Uarch  (one ROM byte per clock)  refines  Ingot4Isa  (one instruction per step)
//! ```
//!
//! This file checks four things about that document.
//!
//! | test | says | word |
//! |---|---|---|
//! | the committed receipt | the claim discharges and `check` reproduces the bytes | `checked` |
//! | lowering depth | every next-state model and both `step`s stay at or under 48 of 64 | `tested` |
//! | lock-step | `Ingot4Isa` equals the Rust `ingot4_isa` step on every case class | `tested` |
//! | mutants | a wrongly rotated stack is refuted | `tested` |
//!
//! The lock-step run matters more than usual here: both machines call the same helpers
//! (`add5`, `reg_read`, ...), so the claim says nothing about what those helpers compute.

use coding_adventures_warrant_grammar::checker::FlatLeaf;
use coding_adventures_warrant_grammar::codegen::{CodegenLimits, EvalValue, Evaluator};
use cpu_lockstep::ArchState;
use hw_proof::labels::label_warrant;
use hw_proof::Rung;
use ingot4_isa::concrete::{step_cases, Case};
use ingot4_isa::{Defect, Isa};
use warrant_bitblast::{lower_flat, AigBackend, BlastLimits, LowerLimits};
use warrant_machine::discharge::discharge_document;
use warrant_machine::load::with_document;
use warrant_machine::receipt::verify_receipt;
use warrant_machine::value::{encode, flat};
use warrant_machine::DischargeLimits;

const DOC: &str = include_str!("../../../../specs/hardware/ingot4-isa.warrant");
const RECEIPT: &str = include_str!("../../../../specs/hardware/ingot4-isa.receipt");

/// The models both machines' `step` call: the label names them.
const SHARED: [&str; 9] = [
    "add5",
    "carry_bit",
    "hi",
    "jcn_any",
    "jcn_taken",
    "lo",
    "reg_read",
    "sub5",
    "two_byte",
];

// ------------------------------------------------------------------ the claim --

#[test]
fn the_committed_receipt_is_the_recomputed_one_and_the_claim_is_checked() {
    let limits = DischargeLimits::default();
    let generated = verify_receipt(DOC.as_bytes(), "ingot4-isa", RECEIPT.as_bytes(), &limits)
        .unwrap_or_else(|d| panic!("{d}"));
    let [(name, report)] = &generated.claims[..] else {
        panic!("one claim");
    };
    assert_eq!(name, "step");
    assert_eq!(report.rung, Rung::Checked);
    assert_eq!(report.label, label_warrant(true, &SHARED));
    let ids: Vec<&str> = report.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(
        ids,
        ["step/inv/base", "step/inv/step", "step/init", "step/refine"]
    );
}

#[test]
fn a_wrongly_rotated_stack_is_refuted_and_a_slot_read_twice_is_refused() {
    let right = "s.r15, s.e1, s.e2, s.e0,";
    assert!(DOC.contains(right));
    let run = |wrong: &str| {
        let doc = DOC.replace(right, wrong);
        discharge_document(doc.as_bytes(), "step", &DischargeLimits::default())
            .expect_err("the mutant must be refused")
    };
    // The netlist's numbering taken for the ISA's: wrong at the first push or pop.
    let d = run("s.r15, s.e0, s.e1, s.e2,");
    assert_eq!(d.code, "W0818", "{d}");
    assert!(d.detail.contains("refine (c)"), "{d}");
    // The other rotation is wrong too.
    let d = run("s.r15, s.e2, s.e0, s.e1,");
    assert_eq!(d.code, "W0818", "{d}");
    // One slot feeding two ISA slots leaves another accounted for by nothing.
    let d = run("s.r15, s.e0, s.e2, s.e0,");
    assert_eq!(d.code, "W0816", "{d}");
}

// ------------------------------------------------------------ lowering depth --

/// The most a model may nest (the ceiling is 64, VER04y 13 slice 7).
const DEPTH_BOUND: u32 = 48;

/// The recorded maxima (README and VER04y 13, as built).
const ISA_STEP_DEPTH: u32 = 32;
const UARCH_STEP_DEPTH: u32 = 32;

/// The least `max_depth` at which `model` lowers: the depth it reaches. The search also
/// shows that one less is refused, so the number is not merely an upper bound.
fn lowering_depth(model: &str, widths: &[u32]) -> u32 {
    with_document(DOC.as_bytes(), |file, checked| {
        let lowers = |max_depth: u32| {
            let mut b = AigBackend::new(BlastLimits::default().max_ands);
            let args: Vec<_> = widths.iter().map(|&w| b.input(w)).collect();
            let limits = LowerLimits {
                max_depth,
                ..LowerLimits::default()
            };
            lower_flat(&mut b, file, checked, model, &args, limits)
        };
        assert!(lowers(64).is_ok(), "{model}: {:?}", lowers(64).err());
        let (mut lo, mut hi) = (0u32, 64u32);
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if lowers(mid).is_ok() {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        let refused = lowers(hi - 1).expect_err(model);
        assert_eq!(refused.budget_detail(), Some("lowering depth"), "{model}");
        hi
    })
    .unwrap_or_else(|d| panic!("{d}"))
}

fn widths(layout: &[FlatLeaf]) -> Vec<u32> {
    layout.iter().map(|l| l.width).collect()
}

/// `(state widths ++ input widths)` of machine `name`.
fn step_widths(name: &str) -> Vec<u32> {
    with_document(DOC.as_bytes(), |_, checked| {
        let m = &checked.machines[name];
        [widths(&m.state_layout), widths(&m.input_layout)].concat()
    })
    .unwrap_or_else(|d| panic!("{d}"))
}

#[test]
fn every_next_state_model_and_both_steps_lower_within_48_levels() {
    let regs = (0..16).map(|i| format!("r{i}"));
    let isa: Vec<String> = [
        "pc", "acc", "cy", "sp", "halted", "stack0", "stack1", "stack2",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain(regs.clone())
    .map(|f| format!("isa_{f}"))
    .collect();
    let uarch: Vec<String> = [
        "pc", "acc", "cy", "sp", "halted", "e0", "e1", "e2", "phase", "ir",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain(regs)
    .map(|f| format!("u_{f}"))
    .collect();
    for (machine, step, fields, recorded) in [
        ("Ingot4Isa", "isa_step", isa, ISA_STEP_DEPTH),
        ("Ingot4Uarch", "u_step", uarch, UARCH_STEP_DEPTH),
    ] {
        let args = step_widths(machine);
        for model in &fields {
            let d = lowering_depth(model, &args);
            println!("depth {model} = {d}");
            assert!(d <= DEPTH_BOUND, "{model} nests {d} deep");
        }
        let d = lowering_depth(step, &args);
        println!("depth {step} = {d}");
        assert!(d <= DEPTH_BOUND, "{step} nests {d} deep");
        assert_eq!(d, recorded, "{step}: update the recorded depth");
    }
}

// ----------------------------------------------------------------- lock-step --

/// xorshift64: a fixed seed, so a failure names a case that can be run again.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// The part of a case the classes name; the rest (registers, stack) is drawn from `rng`.
#[derive(Clone, Copy)]
struct Shape {
    sp: u8,
    halted: bool,
    acc: u8,
    cy: bool,
    pc: u16,
}

const PCS: [u16; 6] = [0x000, 0x0FD, 0x0FE, 0x0FF, 0xFFE, 0xFFF];
const SECOND_BYTES: [u8; 3] = [0x00, 0xFF, 0x5A];

fn case(shape: Shape, byte0: u8, byte1: u8, test: bool, rng: &mut Rng) -> Case {
    let mut regs = [0u8; 16];
    for r in &mut regs {
        *r = (rng.next() & 15) as u8;
    }
    let mut stack = [0u16; 3];
    for s in &mut stack {
        *s = (rng.next() & 0xFFF) as u16;
    }
    Case {
        state: ArchState {
            acc: shape.acc,
            carry: shape.cy,
            regs,
            pc: shape.pc,
            stack,
            stack_ptr: shape.sp,
            halted: shape.halted,
        },
        byte0,
        byte1,
        test,
    }
}

/// Every case class.
///
/// ```text
///   part A   sp 0..3 x halted x acc {0, 15, other} x cy    x b1 (all 256) x b2 (3) x test
///   part B   pc (6 page and wrap edges) x sp 0..3          x b1 (all 256) x b2 (3) x test
///   part C   20,000 cases with every part drawn at random
/// ```
///
/// `sp = 3` is in: the two agree there too, though the claim's invariant excludes it.
fn corpus() -> Vec<Case> {
    let mut rng = Rng(0x1234_5678_9ABC_DEF1);
    let mut shapes = Vec::new();
    for sp in 0..4 {
        for halted in [false, true] {
            for acc in [0, 15, 6] {
                for cy in [false, true] {
                    let pc = PCS[shapes.len() % PCS.len()];
                    shapes.push(Shape {
                        sp,
                        halted,
                        acc,
                        cy,
                        pc,
                    });
                }
            }
        }
    }
    for pc in PCS {
        for sp in 0..4 {
            shapes.push(Shape {
                sp,
                halted: false,
                acc: (sp * 5) & 15,
                cy: sp & 1 == 1,
                pc,
            });
        }
    }
    let mut out = Vec::new();
    for shape in shapes {
        for byte0 in 0..=255u8 {
            for byte1 in SECOND_BYTES {
                for test in [false, true] {
                    out.push(case(shape, byte0, byte1, test, &mut rng));
                }
            }
        }
    }
    for _ in 0..20_000 {
        let x = rng.next();
        let shape = Shape {
            sp: (x & 3) as u8,
            halted: x & 0x1C == 0,
            acc: ((x >> 8) & 15) as u8,
            cy: x & 0x20 != 0,
            pc: ((x >> 16) & 0xFFF) as u16,
        };
        let b = rng.next();
        out.push(case(
            shape,
            b as u8,
            (b >> 8) as u8,
            b & (1 << 16) != 0,
            &mut rng,
        ));
    }
    out
}

/// The 24 fields as the flat bits of `IsaState`: declaration order, low bit first.
fn bits(s: &ArchState) -> Vec<bool> {
    let mut out = Vec::new();
    let mut put = |v: u64, w: u32| out.extend((0..w).map(|i| (v >> i) & 1 == 1));
    put(s.pc.into(), 12);
    put(s.acc.into(), 4);
    put(s.carry.into(), 1);
    s.regs.iter().for_each(|&r| put(r.into(), 4));
    s.stack.iter().for_each(|&v| put(v.into(), 12));
    put(s.stack_ptr.into(), 2);
    put(s.halted.into(), 1);
    out
}

/// Run `f` with the Warrant ISA step: a case to the flat bits of the next state.
fn with_warrant_step<R>(f: impl FnOnce(&mut dyn FnMut(&Case) -> Vec<bool>) -> R) -> R {
    with_document(DOC.as_bytes(), |file, checked| {
        let m = &checked.machines["Ingot4Isa"];
        let mut eval = Evaluator::new_hardware(file, CodegenLimits::default());
        let mut step = |c: &Case| {
            let value = |ty, v: &[bool]| -> EvalValue {
                let mut rest = v;
                let value = encode(&m.records, ty, &mut rest).expect("a value of the type");
                assert!(rest.is_empty());
                value
            };
            let state = value(&m.state, &bits(&c.state));
            let mut input: Vec<bool> = Vec::new();
            for (v, w) in [(c.byte0, 8), (c.byte1, 8), (u8::from(c.test), 1)] {
                input.extend((0..w).map(|i| (v >> i) & 1 == 1));
            }
            let input = value(&m.inputs, &input);
            let next = eval
                .run_machine("Ingot4Isa", &state, &[input])
                .unwrap_or_else(|e| panic!("{c:?}: {e:?}"));
            flat(&next[0]).expect("a hardware value")
        };
        f(&mut step)
    })
    .unwrap_or_else(|d| panic!("{d}"))
}

/// The first case on which the Warrant machine and the Rust model (with `defect`) differ.
fn first_difference(cases: &[Case], defect: Option<Defect>) -> Option<Case> {
    let isa = Isa::new(12).expect("W = 12");
    let want = step_cases(&isa, cases, defect).expect("the Rust model");
    with_warrant_step(|step| {
        cases
            .iter()
            .zip(&want)
            .find(|(c, (next, _))| step(c) != bits(next))
            .map(|(c, _)| *c)
    })
}

#[test]
fn the_warrant_isa_machine_is_lock_step_with_the_rust_model() {
    let cases = corpus();
    // Every first byte of an opcode, and the halted machine, are among them.
    for byte0 in 0..=255u8 {
        assert!(cases.iter().any(|c| c.byte0 == byte0 && !c.state.halted));
        assert!(cases.iter().any(|c| c.byte0 == byte0 && c.state.halted));
    }
    assert_eq!(first_difference(&cases, None), None);
}

#[test]
fn a_halted_warrant_machine_holds_every_field() {
    let cases: Vec<Case> = corpus().into_iter().filter(|c| c.state.halted).collect();
    assert!(!cases.is_empty());
    with_warrant_step(|step| {
        for c in &cases {
            assert_eq!(step(c), bits(&c.state), "{c:?}");
        }
    });
}

/// The comparison above can fail: a model with one rule broken is told apart.
#[test]
fn the_lock_step_run_notices_a_broken_rule() {
    let cases = corpus();
    for defect in [
        Defect::AddIgnoresCarry,
        Defect::JmsPushesPc1,
        Defect::HaltedNotGated,
        Defect::JcnPageOfCurrent,
        Defect::BblPopsNextWriteSlot,
    ] {
        assert!(
            first_difference(&cases, Some(defect)).is_some(),
            "{defect:?} was not noticed"
        );
    }
}
