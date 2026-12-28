//! # `WarrantSystem`: the blasted implementation machine
//!
//! The implementation machine's `step`, `out` and `init` are bit-blasted once into one
//! and-inverter graph, which is what hw-proof's refine driver unrolls:
//!
//! ```text
//!   variables   inputs i (leaf by leaf), then state s (leaf by leaf)
//!   d           step(s, i)         one edge per state bit
//!   o           out(s)             one edge per out bit (no `out` row: none)
//!   I.init      init(s)
//! ```
//!
//! Port names are `i<j>_<path>` and `o<j>_<path>`, unique across inputs and outputs. They are
//! never the model's parameter names: a parameter called `result` would collide with the
//! blaster's scalar output port.
//!
//! ## Sabotage (VER04y 7.4)
//!
//! Each row needs one broken copy of the system that makes its obligation satisfiable. The
//! candidates, in order:
//!
//! 1. the thirteen [`Mutant`] backends, each re-lowering the machine with one wrong primitive;
//! 2. edits of the graph itself, for machines that are pure wiring: `I.init` freed, each
//!    next-state bit inverted, each output bit inverted.
//!
//! A sabotaged system has no second replay engine: it is replayed on its own graph.

use crate::diag::Diagnostic;
use crate::prepare::Prepared;
use bit_blaster::aig::{Aig, Edge};
use bit_blaster::bv::BitVec;
use coding_adventures_warrant_grammar::checker::FlatLeaf;
use hnl_aig::Port;
use hw_proof::{
    Control, ControlScope, Failure, Replay, SystemDescription, SystemIdentity, SystemRules,
    Transition, TransitionParts, TransitionSystem,
};
use std::rc::Rc;
use warrant_bitblast::sabotage::{Mutant, Sabotaged};
use warrant_bitblast::{lower_flat, AigBackend, BlastError, BlastLimits};

/// The graph edits of the second kind of control, at most this many bits of each sort.
const MAX_EDITED_BITS: usize = 64;

/// The blasted machine, before it becomes a [`Transition`].
#[derive(Clone)]
pub struct Built {
    aig: Aig,
    i: Vec<Edge>,
    s: Vec<Edge>,
    d: Vec<Edge>,
    o: Vec<Edge>,
    init: Edge,
    inputs: Vec<(String, usize)>,
    outputs: Vec<(String, usize)>,
}

fn port(name: &str, bits: Vec<Edge>) -> Port {
    Port {
        name: name.to_string(),
        bits: BitVec { bits },
        clock_bit: None,
    }
}

impl Built {
    /// The system's transition.
    pub fn transition(&self) -> Result<Transition, Failure> {
        let split = |list: &[(String, usize)], edges: &[Edge]| {
            let mut at = 0;
            list.iter()
                .map(|(name, w)| {
                    let p = port(name, edges.get(at..at + w).unwrap_or(&[]).to_vec());
                    at += w;
                    p
                })
                .collect::<Vec<_>>()
        };
        Transition::from_parts(TransitionParts {
            aig: self.aig.clone(),
            i: self.i.clone(),
            s: self.s.clone(),
            d: self.d.clone(),
            o: self.o.clone(),
            input_ports: split(&self.inputs, &self.i),
            output_ports: split(&self.outputs, &self.o),
            init: Some(self.init),
        })
    }
}

fn named(prefix: &str, layout: &[FlatLeaf]) -> Vec<(String, usize)> {
    layout
        .iter()
        .enumerate()
        .map(|(j, l)| (crate::spec::leaf_id(prefix, j, l), l.width as usize))
        .collect()
}

/// Blast the implementation machine with `mutant` (`None`: the real lowering).
pub fn build(
    p: &Prepared<'_, '_>,
    limits: BlastLimits,
    mutant: Option<Mutant>,
) -> Result<Built, BlastError> {
    let m = p.impl_m;
    let mut b = Sabotaged::new(AigBackend::new(limits.max_ands), mutant);
    let mut vars = |layout: &[FlatLeaf]| -> Vec<BitVec> {
        layout.iter().map(|l| b.inner.input(l.width)).collect()
    };
    // Inputs first, then state: the order hw-proof requires of the graph's variables.
    let inputs = vars(&m.input_layout);
    let state = vars(&m.state_layout);
    let mut run = |model: &str, args: &[BitVec]| {
        lower_flat(&mut b, p.file, p.checked, model, args, limits.lowering())
    };
    let mut step_args = state.clone();
    step_args.extend(inputs.iter().cloned());
    let d = run(&m.step, &step_args)?;
    let o = match &m.out_model {
        Some(out) => run(out, &state)?,
        None => Vec::new(),
    };
    let init = run(&m.init, &state)?;
    let edges = |v: &[BitVec]| {
        v.iter()
            .flat_map(|x| x.bits.iter().copied())
            .collect::<Vec<_>>()
    };
    let init = edges(&init).first().copied().unwrap_or(Edge::FALSE);
    Ok(Built {
        i: edges(&inputs),
        s: edges(&state),
        d: edges(&d),
        o: edges(&o),
        init,
        inputs: named("i", &m.input_layout),
        outputs: named("o", &m.out_layout),
        aig: b.inner.into_aig(),
    })
}

/// A sabotaged copy: a graph and the identity of the original.
struct Broken {
    t: Transition,
    identity: SystemIdentity,
}

impl TransitionSystem for Broken {
    fn transition(&self) -> &Transition {
        &self.t
    }
    fn identity(&self) -> Result<SystemIdentity, Failure> {
        Ok(self.identity.clone())
    }
    fn rules(&self) -> SystemRules {
        SystemRules {
            requires_reset: false,
        }
    }
    fn controls<'s>(&'s self, _: &ControlScope<'_>) -> Vec<Control<'s>> {
        Vec::new()
    }
}

/// The implementation machine as a [`TransitionSystem`].
pub struct WarrantSystem<'r> {
    t: Transition,
    identity: SystemIdentity,
    description: SystemDescription,
    /// Candidate sabotages: id, what it does, the broken graph.
    broken: Vec<(String, String, Rc<Built>)>,
    /// The second engine (the evaluator).
    replay: &'r dyn Replay,
}

impl<'r> WarrantSystem<'r> {
    /// Blast the machine of `p`. `identity` names the document.
    pub fn new(
        p: &Prepared<'_, '_>,
        limits: BlastLimits,
        identity: SystemIdentity,
        description: SystemDescription,
        replay: &'r dyn Replay,
    ) -> Result<WarrantSystem<'r>, Diagnostic> {
        let real = build(p, limits, None).map_err(blast_diagnostic)?;
        let t = real
            .transition()
            .map_err(|e| Diagnostic::new("W0821", format!("the engine cannot run: {e}")))?;
        let mut broken = Vec::new();
        for m in Mutant::ALL {
            // A mutant the blaster itself refuses (a broken precondition) is no candidate.
            if let Ok(b) = build(p, limits, Some(m)) {
                broken.push((
                    format!("M-warrant-{}", m.name()),
                    format!("lowering with the `{}` backend mutant", m.name()),
                    Rc::new(b),
                ));
            }
        }
        let mut edit = |id: String, what: String, f: &dyn Fn(&mut Built)| {
            let mut b = real.clone();
            f(&mut b);
            broken.push((id, what, Rc::new(b)));
        };
        // `TRUE` is the negation of the constant false edge.
        edit(
            "M-warrant-init-freed".to_string(),
            "I.init replaced by true".to_string(),
            &|b| b.init = !Edge::FALSE,
        );
        for k in 0..real.d.len().min(MAX_EDITED_BITS) {
            edit(
                format!("M-warrant-next-inverted-{k}"),
                format!("next-state bit {k} inverted"),
                &|b| b.d[k] = !b.d[k],
            );
        }
        for k in 0..real.o.len().min(MAX_EDITED_BITS) {
            edit(
                format!("M-warrant-out-inverted-{k}"),
                format!("output bit {k} inverted"),
                &|b| b.o[k] = !b.o[k],
            );
        }
        Ok(WarrantSystem {
            t,
            identity,
            description,
            broken,
            replay,
        })
    }
}

/// W0812 and W0813 pass through from the blaster, naming the model.
pub fn blast_diagnostic(e: BlastError) -> Diagnostic {
    let code = format!("{}", e.code);
    let text = e.to_string();
    let detail = text
        .strip_prefix(&code)
        .map_or(text.as_str(), str::trim_start);
    Diagnostic::new(&code, detail)
}

impl TransitionSystem for WarrantSystem<'_> {
    fn transition(&self) -> &Transition {
        &self.t
    }
    fn identity(&self) -> Result<SystemIdentity, Failure> {
        Ok(self.identity.clone())
    }
    fn rules(&self) -> SystemRules {
        SystemRules {
            requires_reset: false,
        }
    }
    fn description(&self) -> Option<SystemDescription> {
        Some(self.description.clone())
    }
    fn replay(&self) -> Option<&dyn Replay> {
        Some(self.replay)
    }
    fn controls<'s>(&'s self, scope: &ControlScope<'_>) -> Vec<Control<'s>> {
        self.broken
            .iter()
            .take(scope.max_candidates)
            .map(|(id, what, built)| {
                let built = Rc::clone(built);
                let identity = self.identity.clone();
                Control {
                    id: id.clone(),
                    description: what.clone(),
                    reset_network: false,
                    make: Box::new(move || {
                        Ok(Box::new(Broken {
                            t: built.transition()?,
                            identity: identity.clone(),
                        }) as Box<dyn TransitionSystem>)
                    }),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// hw-proof asks a sabotaged copy for nothing but its transition; what it would answer is
    /// still what a system with no reset pin must answer.
    #[test]
    fn a_sabotaged_copy_is_a_system_with_no_reset_pin_and_no_controls() {
        let mut aig = Aig::new();
        let s = aig.input();
        let t = Transition::from_parts(TransitionParts {
            aig,
            i: Vec::new(),
            s: vec![s],
            d: vec![s],
            o: Vec::new(),
            input_ports: Vec::new(),
            output_ports: Vec::new(),
            init: Some(!s),
        })
        .unwrap();
        let identity = SystemIdentity {
            netlist: "n".to_string(),
            module: "m".to_string(),
            module_sha: "n".to_string(),
        };
        let broken = Broken {
            t,
            identity: identity.clone(),
        };
        assert_eq!(broken.identity().unwrap(), identity);
        assert!(!broken.rules().requires_reset);
        let scope = ControlScope {
            form: hw_proof::Form::Init,
            observed: &[],
            dont_care: &[],
            k: 1,
            max_candidates: 4,
        };
        assert!(broken.controls(&scope).is_empty());
        assert!(broken.description().is_none() && broken.replay().is_none());
    }
}
