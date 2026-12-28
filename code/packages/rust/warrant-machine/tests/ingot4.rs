//! # The Ingot-4 claim (VER04y 11 and 13, slice 7)
//!
//! `code/specs/hardware/ingot4-isa.warrant` holds two machines and one claim:
//!
//! ```text
//!   Ingot4Uarch  (one ROM byte per clock)  refines  Ingot4Isa  (one instruction per step)
//! ```
//!
//! This file checks these things about that document.
//!
//! | test | says | word |
//! |---|---|---|
//! | the committed receipt | the claim discharges and `check` reproduces the bytes | `checked` |
//! | lowering depth | every next-state model and both `step`s stay at or under 48 of 64 | `tested` |
//! | lock-step | `Ingot4Isa` equals the Rust `ingot4_isa` step on every case class | `tested` |
//! | footprints | the same, on all inputs of ADD, SUB, the `F` row, JCN and FIM listed below | `exhaustive` |
//! | length | `two_byte`, `done1` and `obs1`/`obs2` agree with the Rust model | `tested` |
//! | mutants | broken stack wiring and broken micro-architecture helpers are refused | `tested` |
//!
//! The lock-step run matters more than usual here: the one-byte arms of the two machines are
//! the same text, so the claim says nothing about what they compute.

use coding_adventures_warrant_grammar::checker::FlatLeaf;
use coding_adventures_warrant_grammar::codegen::{CodegenLimits, EvalValue, Evaluator};
use cpu_lockstep::ArchState;
use hw_proof::labels::label_warrant;
use hw_proof::Rung;
use ingot4_isa::concrete::{fetch_addresses_scalar, step_cases, step_outcomes, Case};
use ingot4_isa::{Defect, Isa};
use std::sync::OnceLock;
use warrant_bitblast::{lower_flat, AigBackend, BlastLimits, LowerLimits};
use warrant_machine::discharge::discharge_document;
use warrant_machine::load::with_document;
use warrant_machine::prepare::with_prepared;
use warrant_machine::receipt::verify_receipt;
use warrant_machine::value::{encode, flat};
use warrant_machine::witness::Judge;
use warrant_machine::DischargeLimits;

const DOC: &str = include_str!("../../../../specs/hardware/ingot4-isa.warrant");
const RECEIPT: &str = include_str!("../../../../specs/hardware/ingot4-isa.receipt");

/// The models both machines' `step` call: the label names them.
const SHARED: [&str; 6] = ["add5", "carry_bit", "hi", "jcn_any", "lo", "two_byte"];

/// `DOC` with every `(from, to)` edit made; each `from` must occur exactly once.
fn edited(edits: &[(&str, &str)]) -> String {
    let mut doc = DOC.to_string();
    for (from, to) in edits {
        assert_eq!(doc.matches(from).count(), 1, "not one {from:?}");
        doc = doc.replace(from, to);
    }
    doc
}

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

/// Each helper the micro-architecture writes for itself is checked against the ISA's by the
/// refinement: one broken point in either text is refuted.
#[test]
fn a_broken_helper_on_either_side_is_refuted() {
    for (from, to) in [
        // The micro-architecture's register tree with two leaves exchanged.
        (
            "(if bit(n, 0) then r3 else r2)",
            "(if bit(n, 0) then r2 else r3)",
        ),
        // Its adder form of SUB without the borrow.
        (
            "zext<5>(bit_xor(rn, bits<4>(15))) + zext<5>(carry_bit(not cy))",
            "zext<5>(bit_xor(rn, bits<4>(15))) + bits<5>(1)",
        ),
        // Its JCN condition with the invert bit read the wrong way round.
        (
            "bit(c, 3) != jcn_any(c, acc, cy, test))",
            "bit(c, 3) == jcn_any(c, acc, cy, test))",
        ),
        // The ISA's register ladder, arithmetic SUB and JCN condition.
        ("if n == bits<4>(9) then r9", "if n == bits<4>(9) then r8"),
        ("bits<5>(16) + zext<5>(acc)", "bits<5>(17) + zext<5>(acc)"),
        (
            "then not jcn_any(c, acc, cy, test) else",
            "then jcn_any(c, acc, cy, test) else",
        ),
    ] {
        let doc = edited(&[(from, to)]);
        let d =
            discharge_document(doc.as_bytes(), "step", &DischargeLimits::default()).expect_err(to);
        assert_eq!(d.code, "W0818", "{to}: {d}");
    }
}

// ------------------------------------------------------------ lowering depth --

/// The most a model may nest (the ceiling is 64, VER04y 13 slice 7).
const DEPTH_BOUND: u32 = 48;

/// The recorded maxima (README and VER04y 13, as built).
const ISA_STEP_DEPTH: u32 = 32;
const UARCH_STEP_DEPTH: u32 = 25;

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
    for (machine, step, prefix, recorded) in [
        ("Ingot4Isa", "isa_step", "isa", ISA_STEP_DEPTH),
        ("Ingot4Uarch", "u_step", "u", UARCH_STEP_DEPTH),
    ] {
        // One model per field of the machine's state, named after it.
        let fields: Vec<String> = with_document(DOC.as_bytes(), |_, checked| {
            let layout = &checked.machines[machine].state_layout;
            layout
                .iter()
                .map(|l| format!("{prefix}_{}", l.path))
                .collect()
        })
        .unwrap_or_else(|d| panic!("{d}"));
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

/// The footprints run in full. In each, the listed values take every combination; the rest of
/// the state is drawn from `rng`, and the machine is running.
///
/// ```text
///   ADD, SUB   n (16) x acc (16) x R[n] (16) x cy      8,192 each
///   F row      low nibble (16) x acc (16) x cy            512
///   JCN        condition (16) x acc (16) x cy x test    1,024
///   FIM        pair (8) x second byte (256)             2,048
/// ```
fn footprints(rng: &mut Rng) -> Vec<Case> {
    let mut out = Vec::new();
    let running = |acc: u8, cy: bool, rng: &mut Rng| Shape {
        sp: (rng.next() % 3) as u8,
        halted: false,
        acc,
        cy,
        pc: (rng.next() & 0xFFF) as u16,
    };
    for acc in 0..16u8 {
        for cy in [false, true] {
            for n in 0..16u8 {
                for rn in 0..16u8 {
                    for row in [0x80u8, 0x90] {
                        let shape = running(acc, cy, rng);
                        let mut c = case(shape, row | n, 0, false, rng);
                        c.state.regs[usize::from(n)] = rn;
                        out.push(c);
                    }
                }
                let shape = running(acc, cy, rng);
                out.push(case(shape, 0xF0 | n, 0, false, rng));
                for test in [false, true] {
                    let shape = running(acc, cy, rng);
                    let offset = rng.next() as u8;
                    out.push(case(shape, 0x10 | n, offset, test, rng));
                }
            }
        }
    }
    for pair in 0..8u8 {
        for byte1 in 0..=255u8 {
            let shape = running((rng.next() & 15) as u8, rng.next() & 1 == 1, rng);
            out.push(case(shape, 0x20 | (pair << 1), byte1, false, rng));
        }
    }
    out
}

/// Every case class: the footprints first, then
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
    let mut out = footprints(&mut rng);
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

/// Run `f` with the ISA step of the Warrant document `doc`: a case to the flat bits of the next
/// state.
fn with_warrant_step<R>(doc: &str, f: impl FnOnce(&mut dyn FnMut(&Case) -> Vec<bool>) -> R) -> R {
    with_document(doc.as_bytes(), |file, checked| {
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

/// The next state the committed document gives for every case of [`corpus`], evaluated once
/// and shared by the tests that read it (the evaluator is the slow side of the comparison).
fn committed_outputs() -> &'static [Vec<bool>] {
    static OUTPUTS: OnceLock<Vec<Vec<bool>>> = OnceLock::new();
    OUTPUTS.get_or_init(|| with_warrant_step(DOC, |step| corpus().iter().map(step).collect()))
}

/// The first case on which `next` (a case's index and value to a next state) and the Rust model
/// (with `defect`) differ.
fn first_difference(
    cases: &[Case],
    defect: Option<Defect>,
    mut next: impl FnMut(usize, &Case) -> Vec<bool>,
) -> Option<Case> {
    let isa = Isa::new(12).expect("W = 12");
    let want = step_cases(&isa, cases, defect).expect("the Rust model");
    cases
        .iter()
        .zip(&want)
        .enumerate()
        .find(|(i, (c, (state, _)))| next(*i, c) != bits(state))
        .map(|(_, (c, _))| *c)
}

/// [`first_difference`] for the committed document.
fn committed_difference(cases: &[Case], defect: Option<Defect>) -> Option<Case> {
    let outputs = committed_outputs();
    first_difference(cases, defect, |i, _| outputs[i].clone())
}

#[test]
fn the_warrant_isa_machine_is_lock_step_with_the_rust_model() {
    let cases = corpus();
    // Every first byte of an opcode, and the halted machine, are among them.
    for byte0 in 0..=255u8 {
        assert!(cases.iter().any(|c| c.byte0 == byte0 && !c.state.halted));
        assert!(cases.iter().any(|c| c.byte0 == byte0 && c.state.halted));
    }
    assert_eq!(committed_difference(&cases, None), None);
}

#[test]
fn a_halted_warrant_machine_holds_every_field() {
    let mut halted = 0;
    for (c, next) in corpus().iter().zip(committed_outputs()) {
        if c.state.halted {
            assert_eq!(next, &bits(&c.state), "{c:?}");
            halted += 1;
        }
    }
    assert!(halted > 0);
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
            committed_difference(&cases, Some(defect)).is_some(),
            "{defect:?} was not noticed"
        );
    }
}

/// The footprints catch a rule wrong at a single point, including the points the refinement
/// cannot see because both machines read the same text.
#[test]
fn a_single_wrong_footprint_is_caught_by_the_lock_step_run() {
    let cases = corpus();
    // ADD: the shared adder, wrong at acc = 1, Rn = 0, cy = 1.
    let add = [(
        "zext<5>(acc) + zext<5>(rn) + zext<5>(carry_bit(cy)))",
        "if acc == bits<4>(1) and rn == bits<4>(0) and cy then bits<5>(21) \
         else zext<5>(acc) + zext<5>(rn) + zext<5>(carry_bit(cy)))",
    )];
    // SUB: the same point in the ISA's own text.
    let sub = [(
        "bits<5>(16) + zext<5>(acc) - zext<5>(rn) - zext<5>(carry_bit(cy)))",
        "if acc == bits<4>(1) and rn == bits<4>(0) and cy then bits<5>(21) \
         else bits<5>(16) + zext<5>(acc) - zext<5>(rn) - zext<5>(carry_bit(cy)))",
    )];
    // RAL: wrong at acc = 3, cy = 1, in both machines alike.
    let arm = "hi(B) == bits<4>(15) and lo(B) == bits<4>(5) \
               then concat(extract<2,0>(s.acc), carry_bit(s.cy))";
    let wrong = "hi(B) == bits<4>(15) and lo(B) == bits<4>(5) \
                 then (if s.acc == bits<4>(3) and s.cy then bits<4>(0) \
                 else concat(extract<2,0>(s.acc), carry_bit(s.cy)))";
    let [isa_from, isa_to, u_from, u_to] = [
        arm.replace('B', "e.b1"),
        wrong.replace('B', "e.b1"),
        arm.replace('B', "e.rom"),
        wrong.replace('B', "e.rom"),
    ];
    let ral = [(&isa_from[..], &isa_to[..]), (&u_from[..], &u_to[..])];

    for (name, edits, refinement_passes) in [
        ("add", &add[..], true),
        ("sub", &sub[..], false),
        ("ral", &ral[..], true),
    ] {
        let doc = edited(edits);
        let claim = discharge_document(doc.as_bytes(), "step", &DischargeLimits::default());
        assert_eq!(claim.is_ok(), refinement_passes, "{name}: {claim:?}");
        let found = with_warrant_step(&doc, |step| first_difference(&cases, None, |_, c| step(c)));
        assert!(found.is_some(), "{name} was not noticed");
    }
}

// ---------------------------------------------------------- length and fetch --

/// `two_byte`, `done1`, `obs1` and `obs2` are not part of `isa_step`, so the run above does
/// not reach them. Compare them with the Rust model's clock count and fetch addresses.
#[test]
fn length_done_and_fetch_address_models_agree_with_the_rust_model() {
    let isa = Isa::new(12).expect("W = 12");
    let mut rng = Rng(0x0DDB_1A5E_5BAD_5EED);
    let mut cases = Vec::new();
    for pc in PCS {
        for halted in [false, true] {
            for byte0 in 0..=255u8 {
                let shape = Shape {
                    sp: 1,
                    halted,
                    acc: 0,
                    cy: true,
                    pc,
                };
                cases.push(case(shape, byte0, 0, false, &mut rng));
            }
        }
    }
    let outcomes = step_outcomes(&isa, &cases, None).expect("the Rust model");
    with_document(DOC.as_bytes(), |file, checked| {
        let limits = DischargeLimits::default();
        with_prepared(file, checked, "step", &limits, |p| {
            let judge = Judge::new(p);
            let m = p.spec_m;
            for (c, outcome) in cases.iter().zip(&outcomes) {
                let state_bits = bits(&c.state);
                let mut rest = &state_bits[..];
                let state = encode(&m.records, &m.state, &mut rest).expect("a state");
                let byte = EvalValue::Bits {
                    width: 8,
                    value: c.byte0.into(),
                };
                let uin = EvalValue::Con {
                    ty: "UIn".into(),
                    index: 0,
                    ctor: "UIn".into(),
                    record: true,
                    fields: vec![byte.clone(), EvalValue::Bool(c.test)],
                };
                let call = |name: &str, args: &[EvalValue]| {
                    flat(&judge.call(name, args).expect(name)).expect(name)
                };
                let two = call("two_byte", std::slice::from_ref(&byte))[0];
                if !c.state.halted {
                    assert_eq!(two, outcome.consumed == 2, "{c:?}");
                }
                let done = call("done1", &[state.clone(), uin.clone()])[0];
                assert_eq!(done, outcome.clocks != 2, "{c:?}");

                // UOut is rom_addr (12), cy, halted, phase.
                let want = |addr: u16, phase: bool| {
                    let mut v: Vec<bool> = (0..12).map(|i| (addr >> i) & 1 == 1).collect();
                    v.extend([c.state.carry, c.state.halted, phase]);
                    v
                };
                let (first, second) = fetch_addresses_scalar(&isa, &c.state).expect("addresses");
                assert_eq!(
                    call("obs1", std::slice::from_ref(&state)),
                    want(first, false),
                    "{c:?}"
                );
                if !done {
                    assert_eq!(call("obs2", &[state, uin]), want(second, true), "{c:?}");
                }
            }
            Ok(())
        })
    })
    .and_then(|r| r)
    .unwrap_or_else(|d| panic!("{d}"));
}
