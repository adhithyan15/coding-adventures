//! # Events, and what the reference says after each one
//!
//! The Icarus vote drives the Verilog with **real events**, not with whole
//! input vectors.  A trace is a list of three kinds of event:
//!
//! ```text
//!   Set { port, bit, value }   one input bit changes; no clock edge
//!   Clock                      the clock bit rises, then falls
//!   Observe                    print the outputs; compare nothing
//! ```
//!
//! One bit changes at a time on purpose.  A `DFF_RS` whose `R` and `S` fall in
//! the same instant is a race in Verilog and in silicon (spec section 2.2,
//! "Releasing R and S together"), so the corpus never asks the simulators to
//! settle it; with one bit per event it cannot arise unless `R` and `S` share a
//! source, which `strict_async` refuses.
//!
//! ## The reference
//!
//! After every event the trace stores the outputs the *executable spec*
//! (`hnl_flat::Machine`, hnl-flat section 1.5) predicts:
//!
//! * `Set`: the asynchronous update `Q := q_eff` happens (spec 1.5 step 1), no
//!   edge.  `Machine` has no "inputs changed, no edge" call, so `q_eff` is
//!   taken from the **`hnl-aig` cut** (an independent implementation of the
//!   same semantics) and stored with `Machine::set_state`.  The outputs
//!   `Machine` then reports are cross-checked against the cut's outputs: the
//!   two implementations must agree at every step or the trace is not built.
//! * `Clock`: `Machine::step` (the whole of section 1.5), then the outputs.
//!
//! ## Time zero
//!
//! Flop state is undefined before the first clock edge or `R`/`S` pulse (spec
//! 2.3).  So **no output is compared before the first `Clock`**: those steps
//! carry `expect: None`.  From the first `Clock` on, every step is compared.

use hnl_aig::import;
use hnl_flat::{FlatNetlist, Machine};

use crate::rng::Rng;

/// One thing that happens to the design.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Input port `port` (index in `net.inputs`), bit `bit`, takes `value`.
    Set { port: usize, bit: u32, value: bool },
    /// A rising then a falling clock edge.
    Clock,
    /// Read the outputs and print them; compare nothing (time zero).
    Observe,
}

/// An event and the outputs the reference expects after it, if compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub event: Event,
    /// All output bits, port after port, LSB first; `None` before arming.
    pub expect: Option<Vec<bool>>,
}

/// The global index (0-based, input ports in order, LSB first) of a port bit.
pub fn global_bit(net: &FlatNetlist, port: usize, bit: u32) -> usize {
    net.inputs[..port]
        .iter()
        .map(|p| p.width as usize)
        .sum::<usize>()
        + bit as usize
}

/// `(port, bit)` of the clock bit, or `None` for a design without flops.
pub fn clock_site(net: &FlatNetlist) -> Option<(usize, u32)> {
    let clk = net.clock_id()?;
    let mut at = 2u32;
    for (p, port) in net.inputs.iter().enumerate() {
        if clk < at + port.width {
            return Some((p, clk - at));
        }
        at += port.width;
    }
    None
}

/// Compute the reference outputs after each event.
pub fn build(net: &FlatNetlist, events: &[Event]) -> Result<Vec<Step>, String> {
    let cut = import(net).map_err(|e| format!("hnl-aig import: {e}"))?;
    let mut machine = Machine::new(net).map_err(|e| format!("machine: {e}"))?;
    let ib = net.input_bits() as usize;
    let clock_global = clock_site(net).map(|(p, b)| global_bit(net, p, b));
    let mut u = vec![false; ib];
    // A design with no flop has no time zero: compare from the start.
    let mut armed = net.flops.is_empty();
    let mut steps = Vec::with_capacity(events.len());
    for &event in events {
        let mut compare = armed;
        match event {
            Event::Set { port, bit, value } => {
                let g = global_bit(net, port, bit);
                if g >= ib || Some(g) == clock_global {
                    return Err(format!("Set on port {port} bit {bit} is not a data input"));
                }
                u[g] = value;
                // Step 1 of section 1.5 only: Q := q_eff, no edge.
                let (o_cut, q_eff) = cut_view(net, &cut, &u, machine.state())?;
                machine
                    .set_state(&q_eff)
                    .map_err(|e| format!("machine: {e}"))?;
                let o = machine.outputs(&u).map_err(|e| format!("machine: {e}"))?;
                if o != o_cut {
                    return Err("hnl-aig and Machine disagree after a Set".to_string());
                }
            }
            Event::Clock => {
                machine.step(&u).map_err(|e| format!("machine: {e}"))?;
                armed = true;
                compare = true;
                let o = machine.outputs(&u).map_err(|e| format!("machine: {e}"))?;
                let (o_cut, _) = cut_view(net, &cut, &u, machine.state())?;
                if o != o_cut {
                    return Err("hnl-aig and Machine disagree after a Clock".to_string());
                }
            }
            Event::Observe => compare = false,
        }
        let expect = if compare {
            Some(machine.outputs(&u).map_err(|e| format!("machine: {e}"))?)
        } else {
            None
        };
        steps.push(Step { event, expect });
    }
    Ok(steps)
}

/// Evaluate the cut on lane 0: `(outputs, q_eff)` for input vector `u` (one
/// bool per input bit, the clock's entry ignored) and stored state `q`.
fn cut_view(
    net: &FlatNetlist,
    cut: &hnl_aig::CutAig,
    u: &[bool],
    q: &[bool],
) -> Result<(Vec<bool>, Vec<bool>), String> {
    let lane = |b: bool| u64::from(b);
    // `cut.i_ids` lists input ids ascending with the clock skipped; id `2 + k`
    // is global bit `k`.
    let i: Vec<u64> = cut
        .i_ids
        .iter()
        .map(|&id| lane(u[(id - 2) as usize]))
        .collect();
    let s: Vec<u64> = q.iter().map(|&b| lane(b)).collect();
    let step = cut
        .step64(&i, &s)
        .map_err(|e| format!("hnl-aig step: {e}"))?;
    debug_assert_eq!(step.o.len() as u64, net.output_bits());
    Ok((
        step.o.iter().map(|w| w & 1 == 1).collect(),
        step.q_eff.iter().map(|w| w & 1 == 1).collect(),
    ))
}

/// The input bits that reach a flop's `R` or `S` pin (through any cone), as
/// `(port, bit)`.  Random stimulus favours them so asynchronous behaviour is
/// exercised often.  An explicit work list, no recursion.
pub fn async_inputs(net: &FlatNetlist) -> Vec<(usize, u32)> {
    let q0 = net.first_flop_id() as u32;
    let c0 = net.first_cell_id() as u32;
    let clock = net.clock_id();
    let mut seen = vec![false; net.id_count() as usize];
    let mut work: Vec<u32> = net
        .flops
        .iter()
        .flat_map(|f| [f.r, f.s])
        .flatten()
        .collect();
    let mut bits = Vec::new();
    while let Some(id) = work.pop() {
        if seen[id as usize] {
            continue;
        }
        seen[id as usize] = true;
        if id >= c0 {
            work.extend(net.cells[(id - c0) as usize].ins.iter().copied());
        } else if id >= 2 && id < q0 && Some(id) != clock {
            bits.push(id);
        }
    }
    bits.sort_unstable();
    bits.iter()
        .filter_map(|&id| {
            let mut at = 2u32;
            for (p, port) in net.inputs.iter().enumerate() {
                if id < at + port.width {
                    return Some((p, id - at));
                }
                at += port.width;
            }
            None
        })
        .collect()
}

/// Seeded random stimulus: a leading `Clock` (arms the comparison), then `n`
/// events, a quarter of them clock edges and a third of the `Set`s on a bit
/// that reaches an asynchronous pin.
pub fn random_events(net: &FlatNetlist, rng: &mut Rng, n: usize) -> Vec<Event> {
    let clock = clock_site(net);
    let favoured = async_inputs(net);
    let data_bits: Vec<(usize, u32)> = net
        .inputs
        .iter()
        .enumerate()
        .flat_map(|(p, port)| (0..port.width).map(move |b| (p, b)))
        .filter(|&site| Some(site) != clock)
        .collect();
    let mut events = if clock.is_some() {
        vec![Event::Clock]
    } else {
        Vec::new()
    };
    for _ in 0..n {
        if clock.is_some() && rng.chance(1, 4) {
            events.push(Event::Clock);
        } else if !data_bits.is_empty() {
            let pool = if !favoured.is_empty() && rng.chance(1, 3) {
                &favoured
            } else {
                &data_bits
            };
            let (port, bit) = pool[rng.below(pool.len())];
            events.push(Event::Set {
                port,
                bit,
                value: rng.bit(),
            });
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use hnl_flat::{read, Limits};

    fn net(text: &str) -> FlatNetlist {
        read(text.as_bytes(), &Limits::default()).unwrap()
    }

    #[test]
    fn dff_r_expectations() {
        // ids: clk 2, rst 3, d 4, Q 5.  Header: PI=3 IB=3 PO=1 OB=1 F=1.
        let n =
            net("hnlf 1 t 3 3 1 1 1 0 0\ni clk 1\ni rst 1\ni d 1\no q 1 5\nf DFF_R 4 2 3\nend\n");
        let ev = [
            Event::Set {
                port: 2,
                bit: 0,
                value: true,
            },
            Event::Observe,
            Event::Clock,
            Event::Set {
                port: 1,
                bit: 0,
                value: true,
            },
            Event::Set {
                port: 1,
                bit: 0,
                value: false,
            },
            Event::Clock,
        ];
        let s = build(&n, &ev).unwrap();
        assert_eq!(s[0].expect, None, "not armed before the first Clock");
        assert_eq!(s[1].expect, None, "Observe never compares");
        assert_eq!(s[2].expect, Some(vec![true]), "the edge loads D");
        assert_eq!(s[3].expect, Some(vec![false]), "R is asynchronous");
        assert_eq!(s[4].expect, Some(vec![false]), "the reset persists");
        assert_eq!(s[5].expect, Some(vec![true]));
    }

    #[test]
    fn the_clock_is_not_a_data_input() {
        let n =
            net("hnlf 1 t 3 3 1 1 1 0 0\ni clk 1\ni rst 1\ni d 1\no q 1 5\nf DFF_R 4 2 3\nend\n");
        let e = build(
            &n,
            &[Event::Set {
                port: 0,
                bit: 0,
                value: true,
            }],
        )
        .unwrap_err();
        assert!(e.contains("not a data input"));
    }

    #[test]
    fn clock_site_and_async_inputs() {
        let n =
            net("hnlf 1 t 3 3 1 1 1 0 0\ni clk 1\ni rst 1\ni d 1\no q 1 5\nf DFF_R 4 2 3\nend\n");
        assert_eq!(clock_site(&n), Some((0, 0)));
        assert_eq!(async_inputs(&n), vec![(1, 0)]);
        assert_eq!(global_bit(&n, 2, 0), 2);
    }

    #[test]
    fn random_events_start_with_a_clock_and_are_seeded() {
        let n =
            net("hnlf 1 t 3 3 1 1 1 0 0\ni clk 1\ni rst 1\ni d 1\no q 1 5\nf DFF_R 4 2 3\nend\n");
        let a = random_events(&n, &mut Rng::new(1), 40);
        let b = random_events(&n, &mut Rng::new(1), 40);
        assert_eq!(a, b);
        assert_eq!(a[0], Event::Clock);
        assert!(a.iter().any(|e| matches!(e, Event::Set { .. })));
        assert!(build(&n, &a).is_ok());
    }

    #[test]
    fn a_design_without_flops_has_no_clock() {
        let n = net("hnlf 1 t 1 1 1 1 0 1 0\ni a 1\no y 1 3\nc NOT 2\nend\n");
        assert_eq!(clock_site(&n), None);
        let ev = random_events(&n, &mut Rng::new(2), 10);
        assert!(!ev.contains(&Event::Clock));
    }
}
