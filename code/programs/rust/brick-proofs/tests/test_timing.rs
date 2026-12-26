//! The `timer` and `clock-enable-div` bricks of slice B6 on the proofs side: registration, the
//! hostile parameter corpus, each model sabotage rejected in every parameter set, **netlist**
//! sabotage rejected by the right model with a counterexample, and parts 2 and 3 of the ING05 2.10
//! pattern.

use brick_models::models::clock_enable_div::{DivModel, Params as DivParams};
use brick_models::models::timer::{Params as TimerParams, TimerModel};
use brick_proofs::bricks::clock_enable_div::Brick as Div;
use brick_proofs::bricks::timer::Brick as Timer;
use brick_proofs::kit::{self, BrickProof, Role, Rung};
use hnl_flat::{Cell, CellKind, FlatNetlist, FlopKind};
use hw_proof::{BrickKind, Claim, Failure, Job, Spec};

/// A brick, its name, its registered parameter strings and its module names.
type Case<'a> = (&'a dyn BrickProof, &'a str, [&'a str; 2], [&'a str; 2]);

#[test]
fn registration() {
    let cases: [Case<'_>; 2] = [
        (
            &Timer,
            "timer",
            [
                "cnt_w=8;compare=1;pre_w=4;reload=1",
                "cnt_w=3;compare=1;pre_w=2;reload=1",
            ],
            ["timer_w8_p4_c1_r1", "timer_w3_p2_c1_r1"],
        ),
        (
            &Div,
            "clock-enable-div",
            ["div_w=16", "div_w=4"],
            ["clock_enable_div_w16", "clock_enable_div_w4"],
        ),
    ];
    for (b, name, params, modules) in cases {
        assert_eq!(b.name(), name);
        // the spec digest covers this brick's own model file
        let own = format!("{}.rs", name.replace('-', "_"));
        assert!(
            b.model_files().iter().any(|(f, _)| f.ends_with(&own)),
            "{name}"
        );
        assert_eq!(b.kind(), BrickKind::Seq);
        assert!(b.time_dependent());
        let sets = b.sets();
        assert_eq!(sets.len(), 2);
        for (i, role) in [Role::Real, Role::Twin].into_iter().enumerate() {
            assert_eq!(
                (sets[i].role, sets[i].params.as_str()),
                (role, params[i]),
                "{name}"
            );
            assert_eq!(sets[i].module, modules[i]);
            for o in ["reset", "miter"] {
                assert!(sets[i].obligations.contains(&o.to_string()), "{name} {o}");
            }
        }
        assert!(sets[1].obligations.contains(&"exhaustive".to_string()));
        assert!(!sets[0].obligations.contains(&"exhaustive".to_string()));
    }
    assert!(
        Timer.invariants().is_empty(),
        "every state is a legal state"
    );
    assert_eq!(Div.invariants(), ["inv"]);
    assert!(kit::registry(&[&Timer, &Div]).is_ok());
}

#[test]
fn hostile_parameter_strings_are_typed_errors() {
    for b in [&Timer as &dyn BrickProof, &Div] {
        for h in b.hostile() {
            assert!(b.build(&h).is_err(), "{h:?}");
        }
        for s in b.sets() {
            assert!(b.build(&s.params).is_ok());
            assert!(b.build(&format!("{};", s.params)).is_err());
        }
    }
}

#[test]
fn every_model_sabotage_is_rejected_by_a_counterexample_in_every_set() {
    assert_eq!(Timer.sabotages().len(), 9);
    assert_eq!(Div.sabotages().len(), 5);
    // the divider also puts the step claim under its invariant to the engine
    for (b, per_set) in [(&Timer as &dyn BrickProof, 1), (&Div, 2)] {
        for i in 0..b.sabotages().len() {
            let what = b.sabotages()[i].clone();
            let mut verdicts = Vec::new();
            let result = b.prove(Some(i), &mut |jobs: &[Job<'_>]| {
                for job in jobs {
                    let r = hw_proof::prove(&job.claim, job.net, &kit::limits());
                    verdicts.push((job.claim.id().to_string(), r.map(|_| ())));
                }
                Err(kit::refusal("probe finished"))
            });
            assert!(result.is_err());
            assert_eq!(verdicts.len(), 2 * per_set, "{what}");
            for (id, v) in verdicts {
                let err = v.expect_err(&format!("{what} accepted for {id}"));
                assert!(
                    matches!(err, Failure::Counterexample(_)),
                    "{what} {id}: {err}"
                );
            }
        }
        assert!(b.prove(Some(99), &mut |_| panic!("no engine")).is_err());
    }
}

// ------------------------------------------------------------------------ netlist sabotage --
//
// Cells must read only earlier ids, so a mutant appends new logic (which may read anything built
// before it) and re-points a flip-flop's D or an output at it, or ties a cell input to a constant.

/// The `Q` id of flop `k`.
fn q(net: &FlatNetlist, k: usize) -> u32 {
    u32::try_from(net.first_flop_id()).unwrap() + k as u32
}

fn add_cell(net: &mut FlatNetlist, kind: CellKind, ins: &[u32]) -> u32 {
    let id = u32::try_from(net.first_cell_id()).unwrap() + net.cells.len() as u32;
    net.cells.push(Cell {
        kind,
        ins: ins.to_vec(),
    });
    id
}

fn not(net: &mut FlatNetlist, a: u32) -> u32 {
    add_cell(net, CellKind::Not, &[a])
}

fn and(net: &mut FlatNetlist, a: u32, b: u32) -> u32 {
    add_cell(net, CellKind::And2, &[a, b])
}

fn or(net: &mut FlatNetlist, a: u32, b: u32) -> u32 {
    add_cell(net, CellKind::Or2, &[a, b])
}

fn xor(net: &mut FlatNetlist, a: u32, b: u32) -> u32 {
    add_cell(net, CellKind::Xor2, &[a, b])
}

/// AND of every bit of `bits` (constant 1 for none).
fn all(net: &mut FlatNetlist, bits: &[u32]) -> u32 {
    bits.iter().fold(1, |acc, &b| and(net, acc, b))
}

/// The input pins of the cell driving `id`.
fn pins_of(net: &FlatNetlist, id: u32) -> Vec<u32> {
    let k = id - u32::try_from(net.first_cell_id()).unwrap();
    net.cells[k as usize].ins.clone()
}

/// Rewrite every read of `from` by a combinational cell, except the cells that drive the `D` of a
/// flop in `keep`, to the constant `to`.
fn tie(net: &mut FlatNetlist, from: u32, to: u32, keep: &[usize]) {
    let first = u32::try_from(net.first_cell_id()).unwrap();
    let skipped: Vec<u32> = keep.iter().map(|&k| net.flops[k].d).collect();
    let mut hit = false;
    for (k, c) in net.cells.iter_mut().enumerate() {
        if skipped.contains(&(first + k as u32)) {
            continue;
        }
        for i in &mut c.ins {
            if *i == from {
                *i = to;
                hit = true;
            }
        }
    }
    assert!(hit, "nothing read net {from}");
}

/// Whether the step claim of `spec` (from every state) finds a counterexample in `net`.
fn rejected<S: Spec>(spec: &S, net: &FlatNetlist) -> bool {
    net.validate().expect("the mutant is still a netlist");
    let claim = Claim::step("gate/brick/test/mutant", "", spec);
    match hw_proof::prove(&claim, net, &kit::limits()) {
        Ok(_) => false,
        Err(e) => {
            assert!(matches!(e, Failure::Counterexample(_)), "{e}");
            true
        }
    }
}

/// The mutants of the built `timer`.  Input bit ids: 0 and 1 are the constants, then `clk` 2,
/// `rst` 3, `en` 4, `wr_ctl` 5, `ctl_d` 6 and 7, `wr_cnt` 8, `wdata`, `cmp`, `clear_flag`.
/// Flops: control 0 and 1, then the prescaler, the counter, the flag.
fn timer_mutants(good: &FlatNetlist, w: usize, pw: usize) -> Vec<(&'static str, FlatNetlist)> {
    let (en, wr) = (4u32, 8u32);
    let clear = u32::try_from(8 + 2 * w + 1).unwrap();
    let pre: Vec<usize> = (2..2 + pw).collect();
    let cnt: Vec<usize> = (2 + pw..2 + pw + w).collect();
    let flag = 2 + pw + w;
    assert_eq!(good.flops.len(), flag + 1);

    // the running strobe, and the tick: run and every prescaler bit set
    let tick = |m: &mut FlatNetlist| {
        let (enable, pre_bits): (u32, Vec<u32>) = (q(m, 0), pre.iter().map(|&k| q(m, k)).collect());
        let run = and(m, en, enable);
        let full = all(m, &pre_bits);
        (run, and(m, run, full))
    };
    // cnt == all ones, or (with `early`) all ones minus one
    let at = |m: &mut FlatNetlist, early: bool| {
        let mut bits: Vec<u32> = cnt.iter().map(|&k| q(m, k)).collect();
        if early {
            bits[0] = not(m, bits[0]);
        }
        all(m, &bits)
    };

    let mut out = Vec::new();
    let mut put = |name, m| out.push((name, m));

    let mut m = good.clone();
    let (_, t) = tick(&mut m);
    let nwr = not(&mut m, wr);
    let real = and(&mut m, t, nwr);
    let top = at(&mut m, true);
    m.outputs[1].bits[0] = and(&mut m, real, top);
    put("terminal-off-by-one", m);

    let mut m = good.clone();
    let mode = q(&m, 1);
    tie(&mut m, mode, 0, &[1]);
    put("reload-missing", m);

    let mut m = good.clone();
    let enable = q(&m, 0);
    tie(&mut m, en, 1, &[]);
    tie(&mut m, enable, 1, &[0]);
    put("enable-ignored", m);

    let mut m = good.clone();
    let (_, t) = tick(&mut m);
    let nwr = not(&mut m, wr);
    let real = and(&mut m, t, nwr);
    let top = at(&mut m, false);
    let stick = and(&mut m, real, top);
    for &k in &cnt {
        let d = m.flops[k].d;
        m.flops[k].d = or(&mut m, d, stick);
    }
    put("stops-instead-of-wrapping", m);

    let mut m = good.clone();
    let f = &mut m.flops[cnt[0]];
    f.kind = FlopKind::DffS;
    f.s = f.r.take();
    put("reset-not-zero", m);

    let mut m = good.clone();
    m.flops[flag].d = pins_of(&m, m.flops[flag].d)[0];
    put("flag-not-sticky", m);

    let mut m = good.clone();
    let d = m.flops[flag].d;
    let keep = not(&mut m, clear);
    m.flops[flag].d = and(&mut m, d, keep);
    put("clear-beats-set", m);

    let mut m = good.clone();
    let (run, _) = tick(&mut m);
    let mut bits: Vec<u32> = pre.iter().map(|&k| q(&m, k)).collect();
    bits[0] = not(&mut m, bits[0]);
    let nearly = all(&mut m, &bits);
    let early = and(&mut m, run, nearly);
    let keep = not(&mut m, early);
    for &k in &pre {
        let d = m.flops[k].d;
        m.flops[k].d = and(&mut m, d, keep);
    }
    put("prescaler-wraps-early", m);

    let mut m = good.clone();
    let (_, t) = tick(&mut m);
    let both = and(&mut m, wr, t);
    let d = m.flops[cnt[0]].d;
    m.flops[cnt[0]].d = xor(&mut m, d, both);
    put("write-and-increment", m);

    out
}

#[test]
fn every_timer_netlist_mutant_is_rejected_in_both_sets() {
    for (s, w, pw) in [
        ("cnt_w=8;compare=1;pre_w=4;reload=1", 8, 4),
        ("cnt_w=3;compare=1;pre_w=2;reload=1", 3, 2),
    ] {
        let good = Timer.build(s).unwrap();
        let spec = TimerModel::new(TimerParams {
            cnt_w: w as u64,
            pre_w: pw as u64,
            compare: true,
            reload: true,
        });
        assert!(!rejected(&spec, &good));
        let mutants = timer_mutants(&good, w, pw);
        assert_eq!(mutants.len(), 9);
        for (name, m) in mutants {
            assert!(rejected(&spec, &m), "{name} {s}");
        }
    }
}

/// `a < d` for equal widths, as appended logic.
fn less(net: &mut FlatNetlist, a: &[u32], d: &[u32]) -> u32 {
    let mut lt = 0;
    for (&ai, &di) in a.iter().zip(d) {
        let na = not(net, ai);
        let below = and(net, na, di);
        let diff = xor(net, ai, di);
        let same = not(net, diff);
        let lower = and(net, same, lt);
        lt = or(net, below, lower);
    }
    lt
}

/// The mutants of the built `clock-enable-div`.  Input bit ids: `clk` 2, `rst` 3, then `div`.
/// Each flop's `D` is a `MUX2` of the incremented bit and 0; the output is `wrap AND nonzero`.
fn div_mutants(good: &FlatNetlist, w: usize) -> Vec<(&'static str, FlatNetlist)> {
    let div: Vec<u32> = (0..w).map(|i| 4 + i as u32).collect();
    assert_eq!(good.flops.len(), w);
    let tick = good.outputs[0].bits[0];
    let wrap = pins_of(good, tick)[0];
    let nonzero = pins_of(good, tick)[1];
    let inc: Vec<u32> = good.flops.iter().map(|f| pins_of(good, f.d)[0]).collect();

    // make the flops follow `wrap_new` and the output `wrap_new AND nonzero`
    let rewrap = |m: &mut FlatNetlist, wrap_new: u32| {
        let keep = not(m, wrap_new);
        for (k, &i) in inc.iter().enumerate() {
            m.flops[k].d = and(m, i, keep);
        }
        m.outputs[0].bits[0] = and(m, wrap_new, nonzero);
    };

    let mut out = Vec::new();
    let mut put = |name, m| out.push((name, m));

    let mut m = good.clone();
    for (k, &i) in inc.iter().enumerate() {
        m.flops[k].d = i;
    }
    put("reload-missing", m);

    let mut m = good.clone();
    m.outputs[0].bits[0] = wrap;
    put("zero-ticks", m);

    let mut m = good.clone();
    let count: Vec<u32> = (0..w).map(|k| q(&m, k)).collect();
    let short = less(&mut m, &count, &div);
    let late = not(&mut m, short);
    rewrap(&mut m, late);
    put("period-one-too-long", m);

    // count + 2, with a carry out of the top
    let mut m = good.clone();
    let mut carry = 0;
    let mut plus2 = Vec::new();
    for k in 0..w {
        let c = q(&m, k);
        let add = if k == 1 { 1 } else { 0 };
        let half = xor(&mut m, c, add);
        plus2.push(xor(&mut m, half, carry));
        let c1 = and(&mut m, c, add);
        let c2 = and(&mut m, half, carry);
        carry = or(&mut m, c1, c2);
    }
    let below = less(&mut m, &plus2, &div);
    let no_carry = not(&mut m, carry);
    let short = and(&mut m, below, no_carry);
    let near = not(&mut m, short);
    let early = and(&mut m, near, nonzero);
    m.outputs[0].bits[0] = or(&mut m, tick, early);
    put("pulse-two-wide", m);

    // equality instead of "at or past": a lowered `div` is never met
    let mut m = good.clone();
    let diffs: Vec<u32> = inc
        .iter()
        .zip(&div)
        .map(|(&i, &d)| {
            let x = xor(&mut m, i, d);
            not(&mut m, x)
        })
        .collect();
    let equal = all(&mut m, &diffs);
    rewrap(&mut m, equal);
    put("equality-compare", m);

    let mut m = good.clone();
    let f = &mut m.flops[0];
    f.kind = FlopKind::DffS;
    f.s = f.r.take();
    put("reset-not-zero", m);

    out
}

#[test]
fn every_divider_netlist_mutant_is_rejected_in_both_sets() {
    for w in [16usize, 4] {
        let good = Div.build(&format!("div_w={w}")).unwrap();
        let spec = DivModel::new(DivParams { div_w: w as u64 });
        assert!(!rejected(&spec, &good));
        let mutants = div_mutants(&good, w);
        assert_eq!(mutants.len(), 6);
        for (name, m) in mutants {
            assert!(rejected(&spec, &m), "{name} {w}");
        }
    }
}

#[test]
fn the_pattern_runs_parts_two_and_three() {
    for b in [&Timer as &dyn BrickProof, &Div] {
        let parts = b.pattern().expect("both parts pass");
        let got: Vec<(u8, Rung)> = parts.iter().map(|p| (p.part, p.rung)).collect();
        assert_eq!(
            got,
            [(2, Rung::Exhaustive), (3, Rung::Tested)],
            "{}",
            b.name()
        );
    }
}

/// The external votes (`hnl-verilog-votes`, run locally) are about **these** modules: each record
/// names the module digest of the real set's claim, and both the equivalence and the event
/// simulation passed.  A changed netlist with a stale record fails here.
#[test]
fn the_verilog_votes_are_about_the_claimed_modules() {
    for b in [&Timer as &dyn BrickProof, &Div] {
        let real = &b.sets()[0];
        let digest = kit::module_digest(&b.build(&real.params).unwrap()).unwrap();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../hnl-verilog-votes/results")
            .join(format!("{}.json", real.module));
        let record = std::fs::read_to_string(&path).expect("the committed vote record");
        let hex = digest.strip_prefix("hnlf-sha256:").unwrap();
        assert!(record.contains(&format!("\"hnlf_sha256\": \"{hex}\"")));
        for vote in ["yosys_equiv", "icarus_sim"] {
            assert!(record.contains(&format!("\"{vote}\": {{\"outcome\": \"pass\"")));
        }
    }
}

/// The honest claims, as the engine sees them without a receipt: every job of every set holds.
/// (The receipts and their controls are checked by `brick-proofs check`.)
#[test]
fn every_claim_of_the_unsabotaged_bricks_holds() {
    for b in [&Timer as &dyn BrickProof, &Div] {
        let mut ids = Vec::new();
        let result = b.prove(None, &mut |jobs: &[Job<'_>]| {
            for job in jobs {
                let id = job.claim.id().to_string();
                if let Err(e) = hw_proof::prove(&job.claim, job.net, &kit::limits()) {
                    panic!("{id}: {e}");
                }
                ids.push(id);
            }
            Err(kit::refusal("probe finished"))
        });
        assert!(result.is_err());
        assert!(ids.len() >= 2 * b.sets().len(), "{}: {ids:?}", b.name());
    }
}
