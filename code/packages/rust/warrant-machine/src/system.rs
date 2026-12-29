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
//! candidates of a row, in order:
//!
//! 1. the thirteen [`Mutant`] backends, each re-lowering the machine with one wrong primitive
//!    (always thirteen places: a mutant the blaster refuses is the unbroken machine, which
//!    survives);
//! 2. edits of the graph itself, for machines that are pure wiring, each offered only to the
//!    rows it can affect:
//!
//! ```text
//!   edit                        init  inv/base  inv/step  refine
//!   I.init freed                 x       x
//!   next-state bit k inverted                       x        x
//!   output bit k inverted                                    x
//! ```
//!
//! A sabotaged system has no second replay engine: it is replayed on its own graph.

use crate::diag::Diagnostic;
use crate::discharge::CertificateHook;
use crate::prepare::Prepared;
use bit_blaster::aig::{Aig, Edge};
use bit_blaster::bv::BitVec;
use coding_adventures_warrant_grammar::checker::FlatLeaf;
use hnl_aig::Port;
use hw_proof::{
    Control, ControlScope, Failure, Form, Replay, RowKind, SystemDescription, SystemIdentity,
    SystemRules, Transition, TransitionParts, TransitionSystem,
};
use std::rc::Rc;
use warrant_bitblast::sabotage::{Mutant, Sabotaged};
use warrant_bitblast::{lower_flat, AigBackend, BlastCode, BlastError, BlastLimits};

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

/// One sabotaged copy.
struct Candidate {
    /// The stable id: what the candidate is, not where it stands.
    id: String,
    what: String,
    /// The rows it is offered to.
    forms: &'static [Form],
    built: Rc<Built>,
}

const ALL_FORMS: &[Form] = &[
    Form::Refine,
    Form::ResetSecondForm,
    Form::Init,
    Form::InvBase,
    Form::InvStep,
];
/// The rows that read `I.init`, the next state, and the outputs.
const READS_INIT: &[Form] = &[Form::Init, Form::InvBase];
const READS_NEXT: &[Form] = &[Form::InvStep, Form::Refine];
const READS_OUT: &[Form] = &[Form::Refine];

/// The candidate named `M-warrant-<name>`.
fn candidate(name: &str, what: String, forms: &'static [Form], built: Rc<Built>) -> Candidate {
    let id = format!("M-warrant-{name}");
    Candidate {
        id,
        what,
        forms,
        built,
    }
}

/// The thirteen backend mutants of the machine, each in its own place. `lower` builds one.
///
/// A mutant the blaster refuses (`W0812`: the mutation broke a precondition of the backend)
/// keeps its place as the unbroken machine, which survives as a control, so that the others do
/// not move. A budget that ran out (`W0813`) is not a refusal of the mutant: it is the claim's
/// error.
fn mutants(
    real: &Built,
    lower: impl Fn(Mutant) -> Result<Built, BlastError>,
) -> Result<Vec<Candidate>, Diagnostic> {
    let one = |m: Mutant| {
        let name = m.name();
        let (built, what) = match lower(m) {
            Ok(built) => (built, format!("lowering with the `{name}` backend mutant")),
            Err(e) if e.code == BlastCode::W0812 => {
                let what = format!("the `{name}` mutant could not be built: the unbroken machine");
                (real.clone(), what)
            }
            Err(e) => return Err(blast_diagnostic(e)),
        };
        Ok(candidate(name, what, ALL_FORMS, Rc::new(built)))
    };
    Mutant::ALL.into_iter().map(one).collect()
}

/// The implementation machine as a [`TransitionSystem`].
pub struct WarrantSystem<'r> {
    t: Transition,
    identity: SystemIdentity,
    description: SystemDescription,
    broken: Vec<Candidate>,
    /// The second engine (the evaluator).
    replay: &'r dyn Replay,
    /// A test's hand on the `refine` certificate (`None` in every other use).
    certificate: Option<&'r CertificateHook<'r>>,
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
        let mut broken = mutants(&real, |m| build(p, limits, Some(m)))?;
        let edited = |f: &dyn Fn(&mut Built)| {
            let mut b = real.clone();
            f(&mut b);
            Rc::new(b)
        };
        // `TRUE` is the negation of the constant false edge.
        let freed = edited(&|b| b.init = !Edge::FALSE);
        let what = "I.init replaced by true".to_string();
        broken.push(candidate("init-freed", what, READS_INIT, freed));
        for k in 0..real.d.len().min(MAX_EDITED_BITS) {
            let built = edited(&|b| b.d[k] = !b.d[k]);
            let what = format!("next-state bit {k} inverted");
            let id = format!("next-inverted-{k}");
            broken.push(candidate(&id, what, READS_NEXT, built));
        }
        for k in 0..real.o.len().min(MAX_EDITED_BITS) {
            let built = edited(&|b| b.o[k] = !b.o[k]);
            let what = format!("output bit {k} inverted");
            let id = format!("out-inverted-{k}");
            broken.push(candidate(&id, what, READS_OUT, built));
        }
        Ok(WarrantSystem {
            t,
            identity,
            description,
            broken,
            replay,
            certificate: None,
        })
    }

    /// The same system, with `hook` given the `refine` obligation's DRAT text before it is
    /// checked.
    pub fn handing(mut self, hook: Option<&'r CertificateHook<'r>>) -> Self {
        self.certificate = hook;
        self
    }

    /// The candidates of one form, in order.
    fn candidates(&self, form: Form) -> impl Iterator<Item = &Candidate> {
        self.broken.iter().filter(move |c| c.forms.contains(&form))
    }

    /// The id of the candidate at `index` of the list a row of `kind` was offered, or empty
    /// for a row with no such control.
    pub fn control_id(&self, kind: Option<RowKind>, index: Option<usize>) -> String {
        let form = match kind {
            Some(RowKind::Init) => Form::Init,
            Some(RowKind::InvariantBase) => Form::InvBase,
            Some(RowKind::InvariantStep) => Form::InvStep,
            _ => Form::Refine,
        };
        index
            .and_then(|i| self.candidates(form).nth(i))
            .map(|c| c.id.clone())
            .unwrap_or_default()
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
    fn certificate_in_transit(&self, drat: &mut String) {
        if let Some(hook) = self.certificate {
            hook(drat);
        }
    }
    fn controls<'s>(&'s self, scope: &ControlScope<'_>) -> Vec<Control<'s>> {
        self.candidates(scope.form)
            .take(scope.max_candidates)
            .map(|c| {
                let built = Rc::clone(&c.built);
                let identity = self.identity.clone();
                Control {
                    id: c.id.clone(),
                    description: c.what.clone(),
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
    use warrant_bitblast::BudgetKind;

    /// hw-proof asks a sabotaged copy for nothing but its transition; what it would answer is
    /// still what a system with no reset pin must answer.
    /// The lists are part of the evidence: thirteen backend mutants in fixed places for every
    /// form, then only the graph edits that can affect the form.
    #[test]
    fn each_form_is_offered_the_mutants_and_the_edits_that_can_affect_it() {
        let source = include_str!(
            "../../../../specs/fixtures/warrant-profile-machine-check-v1/pos-refines-two-clock.warrant"
        );
        let limits = crate::limits::DischargeLimits::default();
        crate::load::with_document(source.as_bytes(), |file, checked| {
            crate::prepare::with_prepared(file, checked, "acc_two_clock", &limits, |p| {
                let judge = crate::witness::Judge::new(p);
                let identity = SystemIdentity {
                    netlist: "n".to_string(),
                    module: "m".to_string(),
                    module_sha: "n".to_string(),
                };
                let description = SystemDescription {
                    impl_machine: "a".to_string(),
                    spec_machine: "b".to_string(),
                    layout: "l".to_string(),
                    shared: Vec::new(),
                };
                let system = WarrantSystem::new(p, limits.blast, identity, description, &judge)?;
                // 11 state bits and 5 output bits.
                // Past the thirteen mutants the lists differ by form, and `control_id` must
                // read the list of the row's own kind.
                for (kind, index, id) in [
                    (RowKind::Init, 13, "M-warrant-init-freed"),
                    (RowKind::InvariantBase, 13, "M-warrant-init-freed"),
                    (RowKind::InvariantStep, 13, "M-warrant-next-inverted-0"),
                    (RowKind::InvariantStep, 24, ""),
                    (RowKind::Refine, 13, "M-warrant-next-inverted-0"),
                    (RowKind::Refine, 24, "M-warrant-out-inverted-0"),
                    (RowKind::Init, 14, ""),
                ] {
                    assert_eq!(system.control_id(Some(kind), Some(index)), id, "{kind:?}");
                }
                for (form, edits, freed) in [
                    (Form::Init, 0, true),
                    (Form::InvBase, 0, true),
                    (Form::InvStep, 11, false),
                    (Form::Refine, 11 + 5, false),
                    (Form::ResetSecondForm, 0, false),
                ] {
                    let ids: Vec<String> = system
                        .controls(&ControlScope {
                            form,
                            observed: &[],
                            dont_care: &[],
                            k: 1,
                            max_candidates: 256,
                        })
                        .into_iter()
                        .map(|c| c.id)
                        .collect();
                    let mutants: Vec<String> = Mutant::ALL
                        .iter()
                        .map(|m| format!("M-warrant-{}", m.name()))
                        .collect();
                    assert_eq!(ids[..13], mutants[..]);
                    assert_eq!(ids.len(), 13 + edits + usize::from(freed), "{form:?}");
                    assert_eq!(ids.contains(&"M-warrant-init-freed".to_string()), freed);
                }
                Ok(())
            })
        })
        .unwrap()
        .unwrap();
    }

    #[test]
    fn a_refused_mutant_keeps_its_place_and_a_budget_error_is_passed_on() {
        let real = Built {
            aig: Aig::new(),
            i: Vec::new(),
            s: Vec::new(),
            d: Vec::new(),
            o: Vec::new(),
            init: Edge::FALSE,
            inputs: Vec::new(),
            outputs: Vec::new(),
        };
        let built = |m| {
            if m == Mutant::SubIsAdd {
                return Err(BlastError::precondition("refused"));
            }
            let mut other = real.clone();
            other.init = !Edge::FALSE;
            Ok(other)
        };
        let list = mutants(&real, built).unwrap();
        assert_eq!(list.len(), 13);
        for (c, m) in list.iter().zip(Mutant::ALL) {
            assert_eq!(c.id, format!("M-warrant-{}", m.name()));
        }
        let refused = &list[1];
        assert!(
            refused.what.contains("could not be built"),
            "{}",
            refused.what
        );
        assert_eq!(refused.built.init, real.init);
        assert!(
            list[0].what.starts_with("lowering with"),
            "{}",
            list[0].what
        );

        let out_of_budget = |_| {
            let kind = BudgetKind::AndGates;
            Err(BlastError::budget("step", kind, 1, (0, 0)))
        };
        let e = mutants(&real, out_of_budget).err().unwrap();
        assert_eq!(e.code, "W0813", "{e}");
    }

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
