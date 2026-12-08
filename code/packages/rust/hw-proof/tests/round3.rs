//! Third review round: forms that only enumeration compares, the row grammar, caller text in
//! messages, the chip name, and the survivors of the reviewer's mutation run.

mod common;
use bit_blaster::bv::BitVec;
use cdcl_sat::write_dimacs;
use coding_adventures_sha256::sha256_hex;
use common::*;
use hnl_builder::NetlistBuilder;
use hnl_flat::FlatNetlist;
use hw_proof::receipt::Row;
use hw_proof::{
    check, gen, obligation_cnf, prove, BvDomain, Claim, Code, Concrete, Job, Kind, Lanes, Limits,
    NativeOut, Pred, Spec, SpecIo, SpecOut, Symbolic,
};

fn code<T>(r: Result<T, hw_proof::Failure>) -> Option<Code> {
    match r {
        Ok(_) => panic!("expected a refusal"),
        Err(e) => e.code(),
    }
}

// ------------------------------------------------------------------ L1 --

/// A 16-bit adder (33 input bits) whose carry-out is wrong at exactly one point:
/// a = 0xBEEF, b = 0x1234, cin = 1.
fn trojan_adder(w: usize, ta: u64, tb: u64) -> FlatNetlist {
    let mut b = NetlistBuilder::new("adder");
    let a = b.input("a", w);
    let x = b.input("b", w);
    let cin = b.input_bit("cin");
    let mut carry = cin;
    let mut sum = Vec::new();
    for k in 0..w {
        let s = b.cell("XOR3", &[a[k], x[k], carry]);
        let xy = b.and(a[k], x[k]);
        let xc = b.and(a[k], carry);
        let yc = b.and(x[k], carry);
        carry = b.or_n(&[xy, xc, yc]);
        sum.push(s);
    }
    let mut lits = vec![cin];
    for k in 0..w {
        lits.push(if (ta >> k) & 1 == 1 {
            a[k]
        } else {
            b.not(a[k])
        });
        lits.push(if (tb >> k) & 1 == 1 {
            x[k]
        } else {
            b.not(x[k])
        });
    }
    let trig = b.and_n(&lits);
    let cout = b.xor(carry, trig);
    b.output_bus("sum", &sum);
    b.output_sig("cout", cout);
    flat(b.finish().expect("builds"))
}

fn honest<D: BvDomain>(w: usize, d: &mut D, io: &SpecIo<D::V>) -> (D::V, D::V) {
    let zero = d.constant(1, 0);
    let a = d.concat(&zero, &io.inputs[0]);
    let b = d.concat(&zero, &io.inputs[1]);
    let high = d.constant(w, 0);
    let c = d.concat(&high, &io.inputs[2]);
    let t = d.add(&a, &b);
    let t = d.add(&t, &c);
    (d.slice(&t, w - 1, 0), d.bit(&t, w))
}

#[test]
fn a_two_form_claim_on_a_block_too_big_to_enumerate_is_refused_not_checked() {
    // The symbolic form is "the honest adder, except at the trojan point" (what the netlist
    // does); the concrete and native forms are the honest adder. Above `enum_bits` nothing
    // compares the two forms, so the symbolic one would get a `checked` row for a netlist
    // that is wrong at one point. It is refused instead.
    let w = 16;
    let net = trojan_adder(w, 0xBEEF, 0x1234);
    let trojaned = Claim::from_parts(
        Kind::Comb,
        "gate/t/add16",
        "a+b+cin",
        move |d: &mut Symbolic, io: &SpecIo<BitVec>| {
            let (s, c) = honest(w, d, io);
            let ka = d.constant(w, 0xBEEF);
            let kb = d.constant(w, 0x1234);
            let ea = d.eq(&io.inputs[0], &ka);
            let eb = d.eq(&io.inputs[1], &kb);
            let t = d.and(&ea, &eb);
            let t = d.and(&t, &io.inputs[2]);
            let c = d.xor(&c, &t);
            SpecOut {
                outputs: vec![s, c],
                next: None,
            }
        },
        move |d: &mut Concrete, io: &SpecIo<Lanes>| {
            let (s, c) = honest(w, d, io);
            SpecOut {
                outputs: vec![s, c],
                next: None,
            }
        },
    )
    .with_native(adder_native(w));
    let e = prove(&trojaned, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("only enumeration compares"), "{e}");

    // A native form alone is the same: it too is only compared by enumeration.
    static A: AdderSpec = AdderSpec { w: 16, bug: false };
    let native_only = Claim::comb("gate/t/add16", "s", &A).with_native(adder_native(w));
    assert_eq!(
        code(prove(&native_only, &net, &Limits::default())),
        Some(Code::Hw10)
    );
    // A claim written once is unchanged: the generic spec meets the trojan in the miter (SAT).
    let plain = Claim::comb("gate/t/add16", "s", &A);
    assert_eq!(
        code(prove(&plain, &net, &Limits::default())),
        Some(Code::Hw03)
    );
}

#[test]
fn the_enum_bits_boundary_is_inclusive() {
    // The 4-bit adder has 9 AIG input bits.
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let at = |bits: u32| Limits {
        enum_bits: bits,
        ..Limits::default()
    };
    let plain = |bits| prove(&Claim::comb("gate/t/a", "s", &spec), &net, &at(bits)).unwrap();
    assert_eq!(
        plain(9)
            .calibration
            .expect("9 bits at limit 9: enumerated")
            .cases,
        512
    );
    assert!(
        plain(8).calibration.is_none(),
        "9 bits at limit 8: not enumerated"
    );
    // With a native form, one bit over the limit is a refusal, at the limit it is a pass.
    let native = |bits| {
        prove(
            &Claim::comb("gate/t/a", "s", &spec).with_native(adder_native(4)),
            &net,
            &at(bits),
        )
    };
    assert_eq!(native(9).unwrap().rows.len(), 2);
    assert_eq!(code(native(8)), Some(Code::Hw10));
}

// ------------------------------------------------------------------ L3 --

/// A named edit of a row.
type Case = (&'static str, Box<dyn Fn(&mut Row)>);

fn good_row() -> Row {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let env = CinZero;
    let r = prove(
        &Claim::comb("gate/t/a", "s", &spec).with_env("gate/t/cin0", &env),
        &net,
        &Limits::default(),
    )
    .unwrap();
    r.rows[0].clone()
}

#[test]
fn a_row_renders_only_when_every_field_fits_its_grammar() {
    let good = good_row();
    let text = good.render().unwrap();
    assert!(text.contains(" witness witnessed "), "{text}");
    assert!(good.iface.is_some());
    let h = "0123456789abcdef".repeat(4);
    let mut cases: Vec<Case> = vec![
        (
            "netlist newline",
            Box::new(|r| r.netlist = "hnlf-sha256:aa\nclaim x".into()),
        ),
        (
            "netlist no prefix",
            Box::new({
                let h = h.clone();
                move |r| r.netlist = h.clone()
            }),
        ),
        (
            "netlist upper hex",
            Box::new({
                let h = h.to_uppercase();
                move |r| r.netlist = format!("hnlf-sha256:{h}")
            }),
        ),
        (
            "module_sha short",
            Box::new(|r| r.module_sha = "hnlf-sha256:abcd".into()),
        ),
        (
            "spec proved",
            Box::new(|r| r.spec = "proved".repeat(11)[..64].into()),
        ),
        (
            "spec newline",
            Box::new({
                let h = h.clone();
                move |r| r.spec = format!("{}\n", &h[..63])
            }),
        ),
        ("cnf not hex", Box::new(|r| r.cnf = Some("z".repeat(64)))),
        ("abs short", Box::new(|r| r.abs = Some("ab".into()))),
        (
            "iface newline",
            Box::new(|r| r.iface = Some("K=1,env=a\nb".into())),
        ),
        ("iface bare", Box::new(|r| r.iface = Some("K=1".into()))),
        (
            "iface order",
            Box::new({
                let h = h.clone();
                move |r| r.iface = Some(format!("K=1,inv={h},env={h}"))
            }),
        ),
        (
            "iface word",
            Box::new(|r| r.iface = Some("verified".into())),
        ),
        (
            "label forbidden",
            Box::new(|r| r.label = "SAT-miter, DRAT certificate verified".into()),
        ),
        ("label newline", Box::new(|r| r.label = "x\nclaim y".into())),
        ("label empty", Box::new(|r| r.label = String::new())),
        ("diff_start", Box::new(|r| r.diff_start = Some("anything"))),
    ];
    for (name, f) in cases.drain(..) {
        let mut r = good.clone();
        f(&mut r);
        let e = r.render().expect_err(name);
        assert_eq!(e.code(), Some(Code::Hw10), "{name}: {e}");
        assert!(!e.to_string().contains('\n'), "{name}");
    }
    // The grammars accept what the engine produces: optional parts, collapsed labels.
    let mut r = good.clone();
    r.iface = None;
    r.cnf = None;
    r.abs = Some(h.clone());
    r.diff_start = Some("loaded");
    r.label = hw_proof::labels::label_sat_collapsed(hw_proof::labels::CollapseReason::ConstantFold);
    assert!(r.render().is_ok());
    let mut r = good.clone();
    r.iface = Some(format!("K=1,env={h}"));
    assert!(r.render().is_ok());
    // An invariant digest on a row that cites nothing is an assumption nobody proved.
    r.iface = Some(format!("K=1,inv={h}"));
    assert_eq!(r.render().unwrap_err().code(), Some(Code::Hw10));
    // No constraint, no witness.
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let plain = prove(
        &Claim::comb("gate/t/a", "s", &spec),
        &net,
        &Limits::default(),
    )
    .unwrap();
    assert!(!plain.rows[0].witness);
    assert!(plain.rows[0].render().unwrap().contains(" witness none "));
}

// ------------------------------------------------------------------ L4 --

#[test]
fn caller_text_in_a_claim_id_never_reaches_a_message_unvalidated() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let huge = format!("gate/t/{}", "x".repeat(100_000));
    for id in ["gate/t/a\nclaim x proved", "gate/t/proved", huge.as_str()] {
        let e = prove(&Claim::comb(id, "s", &spec), &net, &Limits::default()).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10));
        let m = e.to_string();
        assert!(m.len() < 400 && !m.contains('\n'), "{} bytes", m.len());
        assert!(!m.to_ascii_lowercase().contains("proved"), "{m}");
    }
    // `gen` echoes a wrong-prefix id escaped, capped and masked.
    let jobs = [Job {
        claim: Claim::comb("other/PROVED\nid", "s", &spec),
        net: &net,
    }];
    let m = gen("t", &Limits::default(), &jobs).unwrap_err().to_string();
    assert!(
        m.contains("must start with gate/t/") && !m.contains('\n'),
        "{m}"
    );
    assert!(!m.to_ascii_lowercase().contains("proved"), "{m}");
    let jobs = [Job {
        claim: Claim::comb(&huge.replace("gate/t", "other"), "s", &spec),
        net: &net,
    }];
    let m = gen("t", &Limits::default(), &jobs).unwrap_err().to_string();
    assert!(m.len() < 400, "{} bytes", m.len());
}

#[test]
fn a_committed_text_with_a_forbidden_word_is_not_echoed_by_check() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let jobs = || {
        vec![Job {
            claim: Claim::comb("gate/t/a", "s", &spec),
            net: &net,
        }]
    };
    let l = Limits::default();
    let text = gen("t", &l, &jobs()).unwrap().text;
    let tampered = text.replacen(
        "claim gate/t/a/miter",
        "claim gate/t/a/miter PROVED Verified",
        1,
    );
    let e = check("t", &l, &jobs(), &tampered).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw09));
    let m = e.to_string().to_ascii_lowercase();
    assert!(!m.contains("proved") && !m.contains("verified"), "{m}");
    assert!(m.contains("stale"));
    // A committed text with an extra row, or a blank line, after `end` is refused.
    for extra in ["claim extra\n", "\n"] {
        assert_eq!(
            code(check("t", &l, &jobs(), &format!("{text}{extra}"))),
            Some(Code::Hw09),
            "{extra:?}"
        );
    }
}

// ------------------------------------------------------------------ L5 --

#[test]
fn the_chip_name_carries_no_forbidden_word_and_an_empty_job_list_is_refused() {
    let l = Limits::default();
    for chip in ["proved", "certified-correct", "x-verified", "silicon"] {
        assert_eq!(code(gen(chip, &l, &[])), Some(Code::Hw10), "{chip}");
    }
    // The refusal is for the chip even when the jobs are fine.
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let jobs = [Job {
        claim: Claim::comb("gate/proved/a", "s", &spec),
        net: &net,
    }];
    assert_eq!(code(gen("proved", &l, &jobs)), Some(Code::Hw10));
    let e = gen("chip", &l, &[]).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    assert!(e.to_string().contains("at least one claim"), "{e}");
    assert_eq!(code(check("chip", &l, &[], "")), Some(Code::Hw10));
}

// ------------------------------------------------------------------ L6 --

#[test]
fn a_comb_claim_needs_no_flops_and_a_step_claim_needs_some() {
    // x10 / p11: a comb claim on a module with flip-flops.
    let e = prove(
        &Claim::comb("gate/t/c", "s", &CounterSpec),
        &counter(),
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    assert!(e.to_string().contains("purely combinational"), "{e}");
    // x11: a step claim on a module with none. The specification's shape is fine for the
    // flop-free xor (an empty next state), so only the shape rule can refuse it.
    struct XorStep;
    impl Spec for XorStep {
        fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
            let y = d.xor(&io.inputs[0], &io.inputs[1]);
            let next = d.constant(0, 0);
            SpecOut {
                outputs: vec![y],
                next: Some(next),
            }
        }
    }
    let e = prove(
        &Claim::step("gate/t/s", "s", &XorStep),
        &xor2(),
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10));
    assert!(e.to_string().contains("at least one flip-flop"), "{e}");
}

#[test]
fn the_cnf_digest_is_the_digest_of_the_obligation() {
    // p22: the `cnf` field is sha256 of the DIMACS of exactly the CNF `obligation_cnf` gives.
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let claim = Claim::comb("gate/t/a", "s", &spec);
    let l = Limits::default();
    let cnf = obligation_cnf(&claim, &net, &l).unwrap();
    let r = prove(&claim, &net, &l).unwrap();
    assert_eq!(
        r.rows[0].cnf.as_deref(),
        Some(sha256_hex(write_dimacs(&cnf).as_bytes()).as_str())
    );
}

#[test]
fn the_native_form_is_compared_on_every_output_port() {
    // n09: right on the sum, wrong only on the carry-out (port 1).
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let wrong_cout = |io: &hw_proof::NativeIo| {
        let t = io.inputs[0] + io.inputs[1] + io.inputs[2];
        NativeOut {
            outputs: vec![t & 15, (t >> 4) ^ 1],
            next: 0,
        }
    };
    let e = prove(
        &Claim::comb("gate/t/a", "s", &spec).with_native(wrong_cout),
        &net,
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw08), "{e}");
    assert!(e.to_string().contains("cout"), "{e}");
}

/// `!clk`: true exactly when the clock bit reads 0.
struct ClockIsZero;
impl Pred for ClockIsZero {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let clk = d.bit(&io.inputs[0], 0);
        d.not(&clk)
    }
}

#[test]
fn a_specification_that_reads_the_clock_bit_sees_zero_in_both_domains() {
    // e11: the counter's port 0 is its clock. An environment "clock is 0" holds on every
    // point only if the concrete form reads 0 there as the symbolic one does; if it read 1 the
    // constraint would be empty and the claim could not pass.
    let (spec, inv, env) = (CounterSpec, NotThree, ClockIsZero);
    let claim = Claim::step("gate/c/counter", "s", &spec)
        .with_inv("i", "r", &inv)
        .with_env("e", &env);
    let r = prove(&claim, &counter(), &Limits::default()).expect("the clock reads 0");
    assert_eq!(r.rows[1].domain, "restricted:e+i");
    assert!(r.rows[1].cases.unwrap() > 0);
}

#[test]
fn limits_are_validated_by_prove_and_by_obligation_cnf_directly() {
    // p18 / x07: not only through `gen`.
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let claim = Claim::comb("gate/t/a", "s", &spec);
    let raised = Limits {
        max_conflicts: 50_001,
        ..Limits::default()
    };
    assert_eq!(code(prove(&claim, &net, &raised)), Some(Code::Hw01));
    assert_eq!(
        code(obligation_cnf(&claim, &net, &raised)),
        Some(Code::Hw01)
    );
    let raised = Limits {
        enum_bits: 31,
        ..Limits::default()
    };
    assert_eq!(code(prove(&claim, &net, &raised)), Some(Code::Hw01));
}
