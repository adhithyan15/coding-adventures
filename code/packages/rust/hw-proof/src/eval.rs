//! # Concrete evaluation: one function that enumeration and replay share
//!
//! A counterexample is only believed after it is **replayed** on the concrete side: the
//! netlist through `CutAig::step64` (the AIG evaluator, an independent reading of the cells)
//! and the specification through the [`Concrete`] domain. Enumeration does the same on 64
//! patterns at a time. Both go through [`lanes_eval`], so "the replay reproduces the
//! disagreement" and "enumeration found a failing pattern" are literally the same computation
//! on different inputs. A single point is 64 identical lanes; lane 0 is read.
//!
//! ```text
//!   i words, s words --step64--> impl o, d          (impl lanes)
//!        |
//!        +--> SpecIo --Concrete spec--> outputs, next    (spec lanes)
//!        |
//!        +--> Env, Inv --Concrete--> ok mask             (lanes where the constraints hold)
//!   bad[g] = OR over bits of (impl[g] ^ spec[g])         per compared group g
//! ```
//!
//! ## Groups
//!
//! The compared *groups* are the output ports in order, then (step claims) `next-state`.
//! `flip = Some(g)` negates every spec bit of group `g`: the spec-side control (`M-spec`, one
//! per group, VER18 7.2 "per-conjunct controls").

use crate::claim::{Claim, Kind, SpecIo, SpecOut};
use crate::domain::{BvDomain, Concrete, Lanes};
use crate::error::{echo, Code, Failure};
use hnl_aig::CutAig;
use hnl_flat::{FlatNetlist, Machine};

/// The compared groups of a cut: names and widths, outputs first, then `next-state`.
pub(crate) fn groups(cut: &CutAig, kind: Kind) -> Vec<(String, usize)> {
    let mut g: Vec<(String, usize)> = cut
        .output_ports
        .iter()
        .map(|p| (p.name.clone(), p.bits.width()))
        .collect();
    if kind == Kind::Step {
        g.push(("next-state".to_string(), cut.s.len()));
    }
    g
}

/// For each input port, for each bit: the index into the primary-input vector `i`, or `None`
/// for the clock bit. Also checks that the walk covers `i` exactly once, in order, and that
/// each non-clock bit really is that `i` edge: the miter's shared inputs and this mapping
/// must agree, or the replay would read the wrong bits.
pub(crate) fn port_map(
    cut: &(impl crate::system::CutShape + ?Sized),
) -> Result<Vec<Vec<Option<usize>>>, Failure> {
    let mut next = 0usize;
    let mut map = Vec::with_capacity(cut.input_ports().len());
    for p in cut.input_ports() {
        let mut row = Vec::with_capacity(p.bits.width());
        for (b, &edge) in p.bits.bits.iter().enumerate() {
            if p.clock_bit == Some(b) {
                row.push(None);
            } else if cut.i().get(next) == Some(&edge) {
                row.push(Some(next));
                next += 1;
            } else {
                return Err(Failure::Internal(format!(
                    "input port {} bit {b} is not primary input {next} of the cut",
                    echo(&p.name)
                )));
            }
        }
        map.push(row);
    }
    if next != cut.i().len() {
        return Err(Failure::Internal(format!(
            "the input ports cover {next} of {} primary inputs",
            cut.i().len()
        )));
    }
    Ok(map)
}

/// The concrete [`SpecIo`] for the input and state words.
pub(crate) fn io_lanes(
    cut: &impl crate::system::CutShape,
    i: &[u64],
    s: &[u64],
) -> Result<SpecIo<Lanes>, Failure> {
    let map = port_map(cut)?;
    let inputs = map
        .iter()
        .map(|row| row.iter().map(|b| b.map_or(0, |k| i[k])).collect())
        .collect();
    Ok(SpecIo {
        inputs,
        state: s.to_vec(),
    })
}

fn hw10(what: impl Into<String>) -> Failure {
    Failure::finding(Code::Hw10, what)
}

/// Refuse a specification output whose shape is not the cut's (`HW10`).
pub(crate) fn check_out_shape(
    out_widths: &[usize],
    next_width: Option<usize>,
    cut: &CutAig,
    kind: Kind,
) -> Result<(), Failure> {
    if out_widths.len() != cut.output_ports.len() {
        return Err(hw10(format!(
            "the specification returns {} outputs, the netlist has {} output ports",
            out_widths.len(),
            cut.output_ports.len()
        )));
    }
    for (k, (&w, p)) in out_widths.iter().zip(&cut.output_ports).enumerate() {
        if w != p.bits.width() {
            return Err(hw10(format!(
                "specification output {k} is {w} bits, port {} is {} bits",
                echo(&p.name),
                p.bits.width()
            )));
        }
    }
    match (kind, next_width) {
        (Kind::Comb, None) => Ok(()),
        (Kind::Comb, Some(_)) => Err(hw10("a comb-equiv specification returns a next state")),
        (Kind::Step, None) => Err(hw10("a step-equiv specification returns no next state")),
        (Kind::Reset | Kind::ResetSecondForm | Kind::Invariant | Kind::Bmc | Kind::Refine, _) => {
            Err(hw10(
                "a reset, invariant, bmc or refine claim has no specification output to compare",
            ))
        }
        (Kind::Step, Some(w)) if w == cut.s.len() => Ok(()),
        (Kind::Step, Some(w)) => Err(hw10(format!(
            "the specification's next state is {w} bits, the netlist has {} state bits",
            cut.s.len()
        ))),
    }
}

/// The result of evaluating a claim on 64 lanes.
pub(crate) struct LaneEval {
    /// Per group: the lanes where impl and spec disagree.
    pub bad: Vec<u64>,
    /// The lanes where the environment and the invariant both hold.
    pub ok: u64,
    /// Per group: the spec's lanes (after any `flip`), for the native cross-check.
    pub spec: Vec<Lanes>,
}

/// Evaluate `claim` against `cut` on the words `i` (one per primary input) and `s` (one per
/// flop), 64 patterns at a time. See the module documentation.
pub(crate) fn lanes_eval(
    claim: &Claim<'_>,
    cut: &CutAig,
    i: &[u64],
    s: &[u64],
    flip: Option<usize>,
) -> Result<LaneEval, Failure> {
    let step = cut
        .step64(i, s)
        .map_err(|e| Failure::Internal(format!("step64: {e}")))?;
    let io = io_lanes(cut, i, s)?;
    let mut dom = Concrete::new();
    let SpecOut { outputs, next } = (claim.conc)(&mut dom, &io);
    let ok_env = match &claim.env {
        Some(c) => {
            let v = (c.conc)(&mut dom, &io);
            one_bit_lanes(&dom, v, "environment")?
        }
        None => !0,
    };
    let mut ok_inv = !0u64;
    for c in &claim.invs {
        let v = (c.conc)(&mut dom, &io);
        ok_inv &= one_bit_lanes(&dom, v, "invariant")?;
    }
    if let Some(f) = dom.fault() {
        return Err(hw10(format!(
            "the specification misused a bit-vector operation: {f}"
        )));
    }
    let widths: Vec<usize> = outputs.iter().map(Vec::len).collect();
    check_out_shape(&widths, next.as_ref().map(Vec::len), cut, claim.kind)?;

    let mut spec: Vec<Lanes> = outputs;
    if let Some(n) = next {
        spec.push(n);
    }
    if let Some(g) = flip {
        let lanes = spec
            .get_mut(g)
            .ok_or_else(|| Failure::Internal(format!("flip group {g} does not exist")))?;
        for w in lanes.iter_mut() {
            *w = !*w;
        }
    }

    // The impl lanes of each group: the output bits are flat in port order.
    let mut bad = Vec::with_capacity(spec.len());
    let mut off = 0usize;
    for (g, lanes) in spec.iter().enumerate() {
        let imp: &[u64] = if g < cut.output_ports.len() {
            let w = cut.output_ports[g].bits.width();
            let r = &step.o[off..off + w];
            off += w;
            r
        } else {
            &step.d
        };
        bad.push(
            imp.iter()
                .zip(lanes)
                .fold(0u64, |acc, (&a, &b)| acc | (a ^ b)),
        );
    }
    Ok(LaneEval {
        bad,
        ok: ok_env & ok_inv,
        spec,
    })
}

pub(crate) fn one_bit_lanes(dom: &Concrete, v: Lanes, what: &str) -> Result<u64, Failure> {
    if let Some(f) = dom.fault() {
        return Err(hw10(format!(
            "the {what} predicate misused an operation: {f}"
        )));
    }
    if v.len() != 1 {
        return Err(hw10(format!(
            "the {what} predicate is {} bits wide, not 1",
            v.len()
        )));
    }
    Ok(v[0])
}

/// The result of evaluating a claim at one point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PointEval {
    /// Per group: do impl and spec disagree here?
    pub bad: Vec<bool>,
    /// Do the environment and the invariant both hold here?
    pub ok: bool,
}

impl PointEval {
    /// Whether any group disagrees.
    pub fn any_bad(&self) -> bool {
        self.bad.iter().any(|&b| b)
    }
}

pub(crate) fn broadcast(bits: &[bool]) -> Vec<u64> {
    bits.iter().map(|&b| if b { !0 } else { 0 }).collect()
}

/// Evaluate at one point: lane 0 of an all-equal-lanes evaluation.
pub(crate) fn point_eval(
    claim: &Claim<'_>,
    cut: &CutAig,
    i: &[bool],
    s: &[bool],
    flip: Option<usize>,
) -> Result<PointEval, Failure> {
    let e = lanes_eval(claim, cut, &broadcast(i), &broadcast(s), flip)?;
    Ok(PointEval {
        bad: e.bad.iter().map(|w| w & 1 == 1).collect(),
        ok: e.ok & 1 == 1,
    })
}

/// An independent replay of one point (VER18 7, the cycle model E1): run the netlist on
/// `hnl_flat::Machine`, which shares no code with `hnl-aig` or the miter, and require that
/// the disagreement pattern it sees is exactly `expect`'s (the one the AIG evaluator saw).
///
/// Enumeration, the counterexample replay and the control replay otherwise all read the
/// outputs through `CutAig::step64`, the same graph the miter was built on; a bug in the AIG
/// import would be common to all of them. This check is the second, unrelated witness. Any
/// mismatch is an **internal error**: two engines that should agree do not. `what` names the
/// call site in that error; the point is `(i, s)`, primary-input bits and state bits.
pub(crate) fn machine_confirms(
    what: &str,
    claim: &Claim<'_>,
    net: &FlatNetlist,
    cut: &CutAig,
    (i, s): (&[bool], &[bool]),
    flip: Option<usize>,
    expect: &PointEval,
) -> Result<(), Failure> {
    let internal = |m: String| Failure::Internal(format!("cycle-model replay of {what}: {m}"));
    let map = port_map(cut)?;
    // The input vector in HNLF port order; the clock bit reads 0 and is ignored by the model.
    let u: Vec<bool> = map
        .iter()
        .flat_map(|row| row.iter().map(|b| b.is_some_and(|k| i[k])))
        .collect();
    let mut m = Machine::new(net).map_err(|e| internal(format!("netlist refused: {e}")))?;
    m.set_state(s).map_err(|e| internal(e.to_string()))?;
    let outs = m.step(&u).map_err(|e| internal(e.to_string()))?;
    let next = m.state().to_vec();

    let e = lanes_eval(claim, cut, &broadcast(i), &broadcast(s), flip)?;
    let mut bad = Vec::with_capacity(e.spec.len());
    let mut off = 0usize;
    for (g, lanes) in e.spec.iter().enumerate() {
        let imp: &[bool] = if g < cut.output_ports.len() {
            let w = cut.output_ports[g].bits.width();
            let r = outs
                .get(off..off + w)
                .ok_or_else(|| internal("the model returned too few output bits".to_string()))?;
            off += w;
            r
        } else {
            &next
        };
        bad.push(
            imp.len() != lanes.len() || imp.iter().zip(lanes).any(|(&a, &w)| a != (w & 1 == 1)),
        );
    }
    if bad != expect.bad {
        return Err(internal(format!(
            "the cycle model sees disagreement {bad:?} where the AIG evaluator saw {:?}",
            expect.bad
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hnl_flat::{Cell, CellKind, FlatNetlist, InputPort, OutputPort};

    fn cut() -> CutAig {
        let net = FlatNetlist {
            top: "inv".into(),
            inputs: vec![InputPort {
                name: "a".into(),
                width: 2,
            }],
            outputs: vec![OutputPort {
                name: "y".into(),
                bits: vec![4],
            }],
            flops: vec![],
            cells: vec![Cell {
                kind: CellKind::And2,
                ins: vec![2, 3],
            }],
            symbols: vec![],
        };
        hnl_aig::import(&net).unwrap()
    }

    #[test]
    fn the_port_map_walks_the_primary_inputs_in_order() {
        let c = cut();
        assert_eq!(port_map(&c).unwrap(), vec![vec![Some(0), Some(1)]]);
    }

    #[test]
    fn a_port_map_that_disagrees_with_the_cut_is_an_internal_error() {
        let mut c = cut();
        c.i.swap(0, 1);
        assert!(matches!(port_map(&c), Err(Failure::Internal(_))));
        let mut c = cut();
        let extra = c.i[0];
        c.i.push(extra);
        let e = port_map(&c).unwrap_err();
        assert!(e.to_string().contains("cover"), "{e}");
    }

    #[test]
    fn the_cycle_model_replay_agrees_or_is_an_internal_error() {
        use crate::claim::{Claim, Kind, SpecOut};
        let net = FlatNetlist {
            top: "inv".into(),
            inputs: vec![InputPort {
                name: "a".into(),
                width: 2,
            }],
            outputs: vec![OutputPort {
                name: "y".into(),
                bits: vec![4],
            }],
            flops: vec![],
            cells: vec![Cell {
                kind: CellKind::And2,
                ins: vec![2, 3],
            }],
            symbols: vec![],
        };
        let c = hnl_aig::import(&net).unwrap();
        // A specification that is wrong exactly when a0 = 1: y = a1.
        let claim = Claim::from_parts(
            Kind::Comb,
            "gate/t/y",
            "s",
            |d, io| SpecOut {
                outputs: vec![d.bit(&io.inputs[0], 1)],
                next: None,
            },
            |d, io| SpecOut {
                outputs: vec![d.bit(&io.inputs[0], 1)],
                next: None,
            },
        );
        for (i, want) in [([true, true], false), ([false, true], true)] {
            let p = point_eval(&claim, &c, &i, &[], None).unwrap();
            assert_eq!(p.bad, vec![want]);
            assert!(
                machine_confirms("a test point", &claim, &net, &c, (&i, &[]), None, &p).is_ok()
            );
            // A claim about what the AIG saw that the model does not see is refused.
            let lie = PointEval {
                bad: vec![!want],
                ok: true,
            };
            let e = machine_confirms("a test point", &claim, &net, &c, (&i, &[]), None, &lie)
                .unwrap_err();
            assert!(matches!(e, Failure::Internal(_)), "{e}");
        }
        // A netlist the model refuses, and one whose input width is not the cut's.
        let p = point_eval(&claim, &c, &[true, true], &[], None).unwrap();
        let mut invalid = net.clone();
        invalid.cells[0].ins = vec![90, 91];
        let e = machine_confirms(
            "a test point",
            &claim,
            &invalid,
            &c,
            (&[true, true], &[]),
            None,
            &p,
        )
        .unwrap_err();
        assert!(e.to_string().contains("netlist refused"), "{e}");
        let mut wider = net.clone();
        wider.inputs[0].width = 3;
        assert!(machine_confirms(
            "a test point",
            &claim,
            &wider,
            &c,
            (&[true, true], &[]),
            None,
            &p
        )
        .is_err());
        // A state vector of the wrong length is the model's refusal, surfaced as internal.
        let p = point_eval(&claim, &c, &[true, true], &[], None).unwrap();
        assert!(machine_confirms(
            "a test point",
            &claim,
            &net,
            &c,
            (&[true, true], &[true]),
            None,
            &p
        )
        .is_err());
    }
}
