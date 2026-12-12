//! The committed receipt, the sabotage controls and the wrong-specification controls.

mod common;
use common::wrong::AluFlipsCarry;
use common::*;

use hnl_aig::import;
use hw_proof::enumerate::enumerate;
use hw_proof::labels::LABEL_SAT_DRAT;
use hw_proof::receipt::{Collapsed, ControlKind, Method, RowVerdict};
use hw_proof::{rung_of, BvDomain, Code, Failure, Limits, Rung, Spec, SpecIo, SpecOut};
use ingot4_proofs::alu_spec::{AluSpec, OPS};
use ingot4_proofs::decoder_spec::DecoderSpec;
use ingot4_proofs::jcn_spec::JcnSpec;
use ingot4_proofs::{
    alu_claim, check_bytes, decoder_claim, generate, jcn_claim, Blocks, Specs, ALU_ID, DECODER_ID,
    JCN_ID,
};

static ALU_SPEC: AluSpec = AluSpec;
static DEC_SPEC: DecoderSpec = DecoderSpec;
static JCN_SPEC: JcnSpec = JcnSpec;

const COMMITTED: &[u8] = include_bytes!("../receipts/blocks.txt");

#[test]
fn the_netlists_have_exactly_the_ports_the_specifications_read() {
    // Port order and width are the contract between a netlist and a specification: a new
    // port, a renamed port or a changed width in `ingot4-netlist` fails here, not silently.
    let b = blocks();
    let ports = |n: &hnl_flat::FlatNetlist| {
        (
            n.inputs
                .iter()
                .map(|p| (p.name.clone(), p.width as usize))
                .collect::<Vec<_>>(),
            n.outputs
                .iter()
                .map(|p| (p.name.clone(), p.bits.len()))
                .collect::<Vec<_>>(),
        )
    };
    let want = |i: &[(&str, usize)], o: &[(&str, usize)]| {
        let f = |v: &[(&str, usize)]| {
            v.iter()
                .map(|(n, w)| (n.to_string(), *w))
                .collect::<Vec<_>>()
        };
        (f(i), f(o))
    };
    assert_eq!(
        ports(&b.alu),
        want(
            &[("op", 4), ("a", 4), ("b", 4), ("cy", 1)],
            &[("result", 4), ("cy_out", 1)]
        )
    );
    assert_eq!(
        ports(&b.decoder),
        want(
            &[("op", 8), ("phase", 1)],
            &[
                ("alu_op", 4),
                ("b_imm", 1),
                ("acc_we", 1),
                ("cy_we", 1),
                ("xch_we", 1),
                ("fim_we", 1),
                ("push", 1),
                ("ret", 1),
                ("jump", 1),
                ("jcn", 1),
                ("halt", 1),
                ("next_phase", 1),
            ]
        )
    );
    assert_eq!(
        ports(&b.jcn),
        want(
            &[("cond", 4), ("acc_zero", 1), ("cy", 1), ("test", 1)],
            &[("taken", 1)]
        )
    );
    assert_eq!(
        [
            b.alu.top.as_str(),
            b.decoder.top.as_str(),
            b.jcn.top.as_str()
        ],
        ["ingot4_alu", "ingot4_decoder", "ingot4_jcn_taken"],
        "the module itself is the top: no wrapper that lists the ports again"
    );
}

fn blocks() -> Blocks {
    Blocks::build().expect("the blocks build")
}

#[test]
fn the_committed_receipt_is_current() {
    let g = check_bytes(&blocks(), &Specs::default(), COMMITTED).expect("the receipt is current");
    assert_eq!(g.text.as_bytes(), COMMITTED);
}

#[test]
fn every_combinational_block_has_a_checked_miter_row_and_a_full_exhaustive_row() {
    let g = generate(&blocks(), &Specs::default()).expect("every gate passes");
    assert_eq!(
        g.reports.len(),
        25,
        "3 combinational, 3 sequential, 2 stacks, the register file and the 2 model siblings (11), 8 resets, 3 stack-pointer invariants, 3 stack claims under them"
    );
    let want = [(ALU_ID, 8192), (DECODER_ID, 512), (JCN_ID, 128)];
    for (report, (id, cases)) in g.reports.iter().zip(want) {
        assert_eq!(report.rows.len(), 2, "{id}");
        let (miter, exhaustive) = (&report.rows[0], &report.rows[1]);
        // The SAT miter: UNSAT with an accepted certificate, and a sabotage control that was SAT.
        assert_eq!(miter.id, format!("{id}/miter"));
        assert_eq!(miter.method, Method::SatDrat);
        assert_eq!(miter.verdict, RowVerdict::Unsat);
        assert_eq!(rung_of(miter), Rung::Checked);
        assert_eq!(miter.control, ControlKind::Sat);
        assert_eq!(
            miter.collapsed,
            Collapsed::No,
            "{id}: a miter that folds proves little"
        );
        assert_eq!(miter.label, LABEL_SAT_DRAT);
        let (k, n) = miter.conj_controls.expect("per-output controls");
        assert!(k == n && n > 0, "{id}: every output's control was killed");
        // The enumeration: every input pattern, the whole domain.
        assert_eq!(exhaustive.id, format!("{id}/exhaustive"));
        assert_eq!(exhaustive.method, Method::Enumerated);
        assert_eq!(exhaustive.domain, "full");
        assert_eq!(exhaustive.cases, Some(cases));
        assert_eq!(rung_of(exhaustive), Rung::Exhaustive);
        assert_eq!(exhaustive.control, ControlKind::Killed);
        // The evidence that is gated and printed, never committed.
        let ev = &report.uncommitted.evidence;
        assert_eq!(ev.certificate.len(), 64);
        assert!(ev.check_work > 0);
        assert!(report.uncommitted.control.starts_with("M-"));
        let cal = report
            .calibration
            .as_ref()
            .expect("enumeration calibrates the SAT run");
        assert_eq!(cal.cases, cases);
        assert!(cal.control_failing > 0);
    }
    assert_eq!(
        g.reports[0].rows[0].conj_controls,
        Some((2, 2)),
        "result and cy_out"
    );
    assert_eq!(
        g.reports[1].rows[0].conj_controls,
        Some((12, 12)),
        "twelve output ports"
    );
}

// ------------------------------------------------------------ sabotage --

/// Every candidate of the whole catalogue was caught: no mutant survived and none was
/// equivalent (the full sweep found 514 ALU, 372 decoder and 24 JCN candidates; a catalogue
/// that shrank below `at_least` would make this check weaker without failing).
fn assert_every_mutant_caught(s: &Sweep, at_least: usize) {
    assert!(s.total >= at_least, "swept only {}", s.total);
    assert_eq!(s.caught, s.total, "{s:?}");
    assert_eq!(s.equivalent, 0, "{s:?}");
}

#[test]
fn a_sabotaged_alu_is_caught_with_a_counterexample_that_replays() {
    let b = blocks();
    let s = sweep(|| alu_claim(&ALU_SPEC), &b.alu, &ALU);
    println!("alu: {s:?}");
    assert_every_mutant_caught(&s, 500);
}

#[test]
fn a_sabotaged_decoder_is_caught_with_a_counterexample_that_replays() {
    let b = blocks();
    let s = sweep(|| decoder_claim(&DEC_SPEC), &b.decoder, &DECODER);
    println!("decoder: {s:?}");
    assert_every_mutant_caught(&s, 350);
}

#[test]
fn a_sabotaged_jcn_condition_is_caught_with_a_counterexample_that_replays() {
    let b = blocks();
    let s = sweep(|| jcn_claim(&JCN_SPEC), &b.jcn, &JCN);
    println!("jcn: {s:?}");
    assert_every_mutant_caught(&s, 20);
}

#[test]
fn one_edited_gate_makes_generate_fail_with_hw03() {
    let mut b = blocks();
    let m = hw_proof::mutate::catalogue(&b.alu, 256)[0].clone();
    b.alu = hw_proof::mutate::apply(&b.alu, &m).expect("an edit");
    let e = generate(&b, &Specs::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw03), "{e}");
    let e = check_bytes(&b, &Specs::default(), COMMITTED).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw03), "{e}");
}

// ----------------------------------------------------- wrong specification --

#[test]
fn an_alu_spec_with_one_carry_inverted_is_caught_by_sat_and_by_enumeration_and_they_agree() {
    let b = blocks();
    let cut = import(&b.alu).expect("imports");
    for op in 1..OPS {
        let wrong = AluFlipsCarry { op };
        let claim = hw_proof::Claim::comb(ALU_ID, "wrong", &wrong)
            .with_native(ingot4_proofs::alu_spec::alu_native);
        // SAT: a counterexample, which names the carry port and nothing else.
        let Err(Failure::Counterexample(c)) = hw_proof::prove(&claim, &b.alu, &Limits::default())
        else {
            panic!("op {op}: the wrong specification was accepted");
        };
        assert_eq!(c.groups, vec!["cy_out".to_string()], "op {op}");
        let p = pattern(&c.i);
        assert_eq!(
            p & 15,
            u64::from(op),
            "the counterexample is for the inverted op"
        );
        // Enumeration: the same specification fails on exactly the 2^9 patterns of that op,
        // and the SAT model is one of them.
        // (No native form here: with one, the engine would stop at HW08 first, because the native
        // form is the right one and the concrete form of the wrong specification differs from
        // it; that refusal is tested below.)
        let bare = hw_proof::Claim::comb("gate/ingot4/alu-wrong", "wrong", &wrong);
        let r = enumerate(&bare, &cut, 30, None, Some(p)).expect("enumerates");
        assert_eq!(r.patterns, 8192);
        assert_eq!(r.failing, 512, "op {op}");
        assert_eq!(
            r.probe_failing,
            Some(true),
            "op {op}: SAT and enumeration agree"
        );
        // And the correct specification passes enumeration, so the 512 are the specification's.
        let good = enumerate(&alu_claim(&ALU_SPEC), &cut, 30, None, None).expect("enumerates");
        let with_native = enumerate(&claim, &cut, 30, None, None).unwrap_err();
        assert_eq!(with_native.code(), Some(Code::Hw08), "{with_native}");
        assert_eq!(good.failing, 0);
    }
}

/// The decoder specification with the `halt` line inverted.
struct WrongDecoder;

impl Spec for WrongDecoder {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let mut out = DecoderSpec.eval(d, io);
        out.outputs[10] = d.not(&out.outputs[10]);
        out
    }
}

#[test]
fn a_decoder_spec_with_halt_inverted_is_caught_by_sat_and_by_enumeration_and_they_agree() {
    let b = blocks();
    let cut = import(&b.decoder).expect("imports");
    let claim = hw_proof::Claim::comb("gate/ingot4/decoder-wrong", "wrong", &WrongDecoder);
    let Err(Failure::Counterexample(c)) = hw_proof::prove(&claim, &b.decoder, &Limits::default())
    else {
        panic!("the wrong specification was accepted");
    };
    assert_eq!(c.groups, vec!["halt".to_string()]);
    let r = enumerate(&claim, &cut, 30, None, Some(pattern(&c.i))).expect("enumerates");
    assert_eq!(r.failing, 512, "an inverted line differs on every pattern");
    assert_eq!(r.probe_failing, Some(true));
}

#[test]
fn a_wrong_native_form_is_hw08_not_a_pass() {
    // The symbolic specification is right and the native form is wrong: SAT says UNSAT, and the
    // engine refuses because enumeration compares the two spellings of the specification.
    let b = blocks();
    let claim = hw_proof::Claim::comb("gate/ingot4/alu-native", "native drift", &ALU_SPEC)
        .with_native(|io| {
            let mut o = ingot4_proofs::alu_spec::alu_native(io);
            o.outputs[0] ^= 1;
            o
        });
    let e = hw_proof::prove(&claim, &b.alu, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw08), "{e}");
}
