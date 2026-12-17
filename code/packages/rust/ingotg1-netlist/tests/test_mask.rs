//! G1-02: `ig1_mask`, exhaustive over its whole input space, against `ingotg1-isa`.
//!
//! The unit has ten one-bit inputs, so the check enumerates **2^10 = 1024** input vectors and
//! asserts that is the number it enumerated.
//!
//! Where does the expected value come from?
//!
//! * For every input vector in which at most one of the five instruction-class lines
//!   (`we out cmp mset mnot`) is high (what a decoder can produce: 6 combinations x 2^5 free
//!   bits = **192** vectors), the expectation is read from the
//!   **ISA model**: build a real instruction byte of that class, give the model the matching
//!   state and `t`, run `ingotg1_isa::step` on the concrete domain and observe the result.
//! * For the other **832** vectors (two class lines high at once, which no decoder produces)
//!   there is no instruction, so the expectation is a plain restatement of the priority
//!   `MNOT` over `MSET` over `CMP`, which is the order of the model's mux chain. A separate
//!   test checks that this plain restatement agrees with the ISA model on all 192 legal
//!   vectors. `test_compose.rs` closes the loop: it wires the real decoder to the mask unit
//!   and compares with the ISA model, so the premise that a decoder only produces legal
//!   vectors is itself checked.

mod common;

use common::*;
use gate_netlist_format::Netlist;
use hnl_builder::{NetlistBuilder, Sig};
use ingotg1_isa::concrete::step_cases;
use ingotg1_isa::opcodes::{encode, Instr, Op2, END_BYTE, MNOT_BYTE, MSET_BYTE};
use ingotg1_isa::state::{ArrayScalar, Clock};
use ingotg1_netlist::{
    done_gate, done_next, lane_mask, mask, mask_inputs_from, mask_module, mask_outputs_to_vec,
    MaskFault, MaskInputs, MASK_INPUTS, MASK_OUTPUTS,
};

const INS: [(&str, u32); 10] = [
    ("moff", 1),
    ("done", 1),
    ("start", 1),
    ("end", 1),
    ("we", 1),
    ("out", 1),
    ("cmp", 1),
    ("cond", 1),
    ("mset", 1),
    ("mnot", 1),
];
const OUTS: [(&str, u32); 6] = [
    ("moff_next", 1),
    ("wr_en", 1),
    ("out_en", 1),
    ("done_eff", 1),
    ("go", 1),
    ("done_next", 1),
];

/// The block, built inline with an optional fault, as a top-level netlist.
fn mask_nl(fault: Option<MaskFault>) -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let s: [Sig; 10] = std::array::from_fn(|k| b.input_bit(MASK_INPUTS[k]));
    let o = mask(&mut b, &mask_inputs_from(&s), fault);
    for (port, sig) in MASK_OUTPUTS.iter().zip(mask_outputs_to_vec(&o)) {
        b.output_sig(port, sig);
    }
    b.finish().expect("build")
}

/// The block as the module `ig1_mask`, instantiated once in a top netlist.
fn mask_instance_nl() -> Netlist {
    let mut b = NetlistBuilder::new("top");
    let name = mask_module(&mut b);
    let ins: Vec<_> = INS.iter().map(|&(p, _)| b.input(p, 1)).collect();
    let conns: Vec<(&str, &_)> = INS.iter().map(|&(p, _)| p).zip(ins.iter()).collect();
    let o = b.instance("u_mask", &name, &conns);
    for &(p, _) in &OUTS {
        let s = b.out_sig(&o, p);
        b.output_sig(p, s);
    }
    b.finish().expect("build")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct In {
    moff: bool,
    done: bool,
    start: bool,
    end: bool,
    we: bool,
    out: bool,
    cmp: bool,
    cond: bool,
    mset: bool,
    mnot: bool,
}

fn decode_in(v: &[u64]) -> In {
    let b = |k: usize| v[k] == 1;
    In {
        moff: b(0),
        done: b(1),
        start: b(2),
        end: b(3),
        we: b(4),
        out: b(5),
        cmp: b(6),
        cond: b(7),
        mset: b(8),
        mnot: b(9),
    }
}

/// `(moff_next, wr_en, out_en, done_eff, go, done_next)`.
type Outs = (bool, bool, bool, bool, bool, bool);

fn pack(o: Outs) -> Vec<u64> {
    [o.0, o.1, o.2, o.3, o.4, o.5]
        .iter()
        .map(|&x| u64::from(x))
        .collect()
}

/// The plain restatement of spec 2.4, written with ordinary booleans and no shared helper.
fn plain(i: In) -> Outs {
    let done_eff = i.done && !i.start;
    let go = !done_eff;
    let m = !i.moff;
    let m_eff = i.start || m;
    let live = m_eff && go;
    // priority: MNOT, then MSET, then CMP, else keep m_eff
    let m_new = if i.mnot {
        !m_eff
    } else if i.mset {
        true
    } else if i.cmp {
        m_eff && i.cond
    } else {
        m_eff
    };
    let moff_next = if go { !m_new } else { i.moff };
    (
        moff_next,
        i.we && live,
        i.out && live,
        done_eff,
        go,
        done_eff || i.end,
    )
}

/// How many of the five instruction-class lines (`we out cmp mset mnot`) are high.
fn classes_high(i: In) -> usize {
    [i.we, i.out, i.cmp, i.mset, i.mnot]
        .iter()
        .filter(|&&x| x)
        .count()
}

/// The ISA model's answer for a legal vector (at most one class line high). Returns one
/// `Outs` per instruction variant of the class (the two compares give two variants).
fn from_isa(i: In) -> Vec<Outs> {
    // t = 0 for start, any non-zero slot otherwise.
    let t = if i.start { 0 } else { 5 };
    // (byte, r0, r1, observe) per variant
    let mut variants: Vec<(u8, u8, u8)> = Vec::new();
    if i.we {
        // LDI r0,5 with r0 = 0: a write is visible as r0 becoming 5.
        variants.push((encode(Instr::Ldi { rd: 0, imm: 5 }), 0, 0));
    } else if i.out {
        // OUT r0 with r0 = 0x3F, c = 0: a write is visible as c becoming 0x3F.
        variants.push((encode(Instr::Out { rs: 0 }), 0x3F, 0));
    } else if i.cmp {
        // CMPLT r0,r1 with r0 = 0: cond = (0 < r1). CMPEQ r0,r1 with r0 = 0: cond = (0 == r1).
        let lt = encode(Instr::Two {
            op: Op2::CmpLt,
            rd: 0,
            rs: 1,
        });
        let eq = encode(Instr::Two {
            op: Op2::CmpEq,
            rd: 0,
            rs: 1,
        });
        variants.push((lt, 0, u8::from(i.cond)));
        variants.push((eq, 0, u8::from(!i.cond)));
    } else if i.mset {
        variants.push((MSET_BYTE, 0, 0));
    } else if i.mnot {
        variants.push((MNOT_BYTE, 0, 0));
    } else {
        variants.push((0xE6, 0, 0)); // a reserved byte: NOP
    }
    variants
        .into_iter()
        .map(|(byte, r0, r1)| {
            let mut s = ArrayScalar::default();
            s.lanes[0].moff = i.moff;
            s.lanes[0].r[0] = r0;
            s.lanes[0].r[1] = r1;
            s.done = i.done;
            let clock = |byte| Clock {
                byte,
                t,
                g: 0,
                y: 0,
                f: 0,
            };
            // lane results for this class byte
            let after = step_cases(&[(s, clock(byte))]).expect("model")[0];
            let wr = if i.we {
                after.lanes[0].r[0] == 5
            } else {
                false
            };
            let out = if i.out {
                after.lanes[0].c == 0x3F
            } else {
                false
            };
            // `done`: the byte is END when `end` is high (the class byte is never END).
            let done_byte = if i.end { END_BYTE } else { byte };
            let done_after = step_cases(&[(s, clock(done_byte))]).expect("model")[0].done;
            let done_eff_obs = step_cases(&[(s, clock(0xE6))]).expect("model")[0].done;
            (
                after.lanes[0].moff,
                wr,
                out,
                done_eff_obs, // NOP leaves done' = done_eff
                !done_eff_obs,
                done_after,
            )
        })
        .collect()
}

fn model(v: &[u64]) -> Vec<u64> {
    let i = decode_in(v);
    if classes_high(i) <= 1 {
        let all = from_isa(i);
        let first = all[0];
        assert!(
            all.iter().all(|o| *o == first),
            "the ISA model's variants of one class disagree for {i:?}: {all:?}"
        );
        pack(first)
    } else {
        pack(plain(i))
    }
}

fn check(nl: &Netlist) -> Result<usize, String> {
    exhaustive(nl, &INS, &OUTS, &model)
}

#[test]
fn exhaustive_over_all_1024_inputs_192_against_the_isa_and_832_against_the_plain_priority() {
    let nl = mask_nl(None);
    assert_valid(&nl);
    let n = check(&nl).expect("ig1_mask equals the ISA model");
    let bits: u32 = INS.iter().map(|x| x.1).sum();
    assert_eq!(bits, 10);
    assert_eq!(n, 1usize << bits, "enumerated count must equal 2^inputs");
    assert_eq!(n, 1024);
}

#[test]
fn the_module_form_is_the_same_function() {
    let nl = mask_instance_nl();
    assert_valid(&nl);
    assert_eq!(check(&nl).expect("module form"), 1024);
    assert_eq!(cell_count(&nl), cell_count(&mask_nl(None)));
}

#[test]
fn the_plain_restatement_agrees_with_the_isa_model_on_every_legal_vector() {
    let mut legal = 0;
    for idx in 0..1024u64 {
        let v: Vec<u64> = (0..10).map(|k| (idx >> k) & 1).collect();
        let i = decode_in(&v);
        if classes_high(i) <= 1 {
            legal += 1;
            for o in from_isa(i) {
                assert_eq!(o, plain(i), "{i:?}");
            }
        }
    }
    // none, we, out, cmp, mset, mnot: 6 classes x 2^5 free bits (moff, done, start, end, cond)
    assert_eq!(legal, 6 * 32);
}

#[test]
fn the_whole_input_space_is_split_into_legal_and_illegal_vectors() {
    let illegal = (0..1024u64)
        .filter(|idx| {
            let v: Vec<u64> = (0..10).map(|k| (idx >> k) & 1).collect();
            classes_high(decode_in(&v)) > 1
        })
        .count();
    assert_eq!(illegal, 832);
    assert_eq!(1024 - illegal, 192);
}

#[test]
fn cell_count_is_thirteen_and_the_split_is_nine_per_lane() {
    assert_eq!(cell_count(&mask_nl(None)), 13);
    // the shared half: nstart, done_eff, go, done_next
    let mut b = NetlistBuilder::new("top");
    let (done, start, end) = (
        b.input_bit("done"),
        b.input_bit("start"),
        b.input_bit("end"),
    );
    let g = done_gate(&mut b, done, start, None);
    let n = done_next(&mut b, &g, end, None);
    b.output_sig("go", g.go);
    b.output_sig("n", n);
    assert_eq!(cell_count(&b.finish().unwrap()), 4);
    // one lane on top of the shared gate: 9 more
    let mut b = NetlistBuilder::new("top");
    let (done, start) = (b.input_bit("done"), b.input_bit("start"));
    let g = done_gate(&mut b, done, start, None);
    let i = MaskInputs {
        moff: b.input_bit("moff"),
        we: b.input_bit("we"),
        out: b.input_bit("out"),
        cmp: b.input_bit("cmp"),
        cond: b.input_bit("cond"),
        mset: b.input_bit("mset"),
        mnot: b.input_bit("mnot"),
    };
    let l = lane_mask(&mut b, &g, &i, None);
    b.output_sig("m", l.moff_next);
    b.output_sig("w", l.wr_en);
    b.output_sig("u", l.out_en);
    assert_eq!(cell_count(&b.finish().unwrap()), 3 + 9);
}

// ----------------------------------------------------------------- sabotage controls

fn caught(fault: MaskFault) -> String {
    let nl = mask_nl(Some(fault));
    assert_valid(&nl);
    expect_mismatch(check(&nl), &format!("{fault:?}"))
}

#[test]
fn sabotage_replace_instead_of_and_is_caught() {
    let why = caught(MaskFault::ReplaceNotAnd);
    assert!(why.contains("moff_next"), "{why}");
}

#[test]
fn sabotage_mnot_reading_raw_m_is_caught() {
    let why = caught(MaskFault::MnotReadsRawM);
    assert!(why.contains("moff_next"), "{why}");
}

#[test]
fn sabotage_done_never_cleared_is_caught() {
    let why = caught(MaskFault::DoneNeverCleared);
    assert!(
        why.starts_with("output done_eff:") || why.starts_with("output go:"),
        "{why}"
    );
}

#[test]
fn sabotage_slot_zero_end_that_does_not_reset_done_is_caught() {
    let why = caught(MaskFault::SlotZeroEndIgnored);
    assert!(why.contains("done_next"), "{why}");
}

#[test]
fn sabotage_missing_forcing_at_slot_zero_is_caught() {
    caught(MaskFault::ForcingMissing);
}

#[test]
fn sabotage_write_ignoring_the_mask_is_caught() {
    caught(MaskFault::WriteIgnoresMask);
}

#[test]
fn sabotage_write_ignoring_the_freeze_is_caught() {
    let why = caught(MaskFault::WriteIgnoresFreeze);
    assert!(
        why.starts_with("output wr_en:") || why.starts_with("output out_en:"),
        "{why}"
    );
}

#[test]
fn sabotage_mask_update_ignoring_the_freeze_is_caught() {
    caught(MaskFault::MaskIgnoresFreeze);
}

#[test]
fn every_named_fault_changes_the_netlist_and_is_caught() {
    for f in MaskFault::ALL {
        let good = mask_nl(None);
        let bad = mask_nl(Some(f));
        assert_ne!(
            format!("{:?}", good.flatten().unwrap().modules),
            format!("{:?}", bad.flatten().unwrap().modules),
            "{f:?} built the same netlist"
        );
        expect_mismatch(check(&bad), &format!("{f:?}"));
    }
}

#[test]
fn every_single_cell_mutation_is_caught() {
    let nl = mask_nl(None);
    let (total, alive) = survivors(&nl, &check);
    println!(
        "ig1_mask: swept {total} single-cell mutants, {} survived",
        alive.len()
    );
    assert!(total >= 10, "swept {total} mutants");
    assert!(alive.is_empty(), "mask mutants that survived: {alive:?}");
}
