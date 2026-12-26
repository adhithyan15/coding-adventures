//! # The implementation side: the Warrant machine as a transition system
//!
//! The document's `step` and `init` are lowered once into one and-inverter graph whose inputs
//! are the input record then the state record (the order `hw-proof` requires):
//!
//! ```text
//!   AIG inputs:  i = byte g y f t lane_id (36)   s = r0 r1 r2 r3 moff c d done (46)
//!   edges:       d(s, i) = step(s, i)   (46)     init(s)  (1)    no outputs
//! ```
//!
//! `hw-proof`'s refine driver then unrolls one clock, compares every state field with the Rust
//! model, solves the CNF with `cdcl-sat` and replays the DRAT certificate with `drat-check`.
//! When a model is found (a sabotage control, or a real disagreement), the **interpreter**
//! replays it: it shares no code with the lowering.
//!
//! Each sabotage control is a deliberately wrong copy of the document ([`crate::sabotage`]);
//! the driver requires that at least one is found SAT and replays.

use bit_blaster::aig::{Aig, Edge};
use bit_blaster::bv::BitVec;
use coding_adventures_sha256::sha256_hex;
use hnl_aig::Port;
use hw_proof::{
    ClockRun, Code, Control, ControlScope, Failure, Form, Replay, Symbolic, SystemIdentity,
    SystemRules, Transition, TransitionParts, TransitionSystem,
};

use crate::document::{interpret_init, interpret_step, lower_init, lower_step};
use crate::layout::{pack, unpack, INPUTS, STATE, STATE_BITS};
use crate::sabotage;

/// AND-gate budget of the lowering (the real machine needs a few thousand).
pub const MAX_ANDS: usize = 1 << 17;

/// The name the rows give the module.
pub const MODULE: &str = "ingotg1_warrant_lane";

/// A Warrant document, lowered, as a system `hw-proof` can run the refine driver over.
pub struct WarrantSystem {
    source: String,
    transition: Transition,
    /// Whether this system offers sabotage controls (a control copy offers none).
    controls: bool,
}

fn finding(m: impl Into<String>) -> Failure {
    Failure::finding(Code::Hw10, m)
}

impl WarrantSystem {
    /// Lower `source`. Controls are offered by the system, not by its copies.
    pub fn new(source: &str) -> Result<WarrantSystem, Failure> {
        Ok(WarrantSystem {
            source: source.to_string(),
            transition: build(source).map_err(finding)?,
            controls: true,
        })
    }
}

fn ports(fields: &[(&str, usize)], edges: &[Edge]) -> Vec<Port> {
    let mut at = 0;
    fields
        .iter()
        .map(|&(name, w)| {
            let bits = edges[at..at + w].to_vec();
            at += w;
            Port {
                name: name.to_string(),
                bits: BitVec { bits },
                clock_bit: None,
            }
        })
        .collect()
}

fn build(source: &str) -> Result<Transition, String> {
    let mut aig = Aig::new();
    // The variables: the inputs first, then the state (the order the driver requires).
    let input: Vec<BitVec> = INPUTS
        .iter()
        .map(|&(_, w)| BitVec::input(&mut aig, w))
        .collect();
    let state: Vec<BitVec> = STATE
        .iter()
        .map(|&(_, w)| BitVec::input(&mut aig, w))
        .collect();
    let mut d = Symbolic::new(aig, MAX_ANDS);
    let next = lower_step(&mut d, source, &state, &input)?;
    let init = lower_init(&mut d, source, &state)?;
    let i: Vec<Edge> = input.iter().flat_map(|v| v.bits.clone()).collect();
    let s: Vec<Edge> = state.iter().flat_map(|v| v.bits.clone()).collect();
    let input_ports = ports(&INPUTS, &i);
    Transition::from_parts(TransitionParts {
        aig: d.into_aig(),
        i,
        s,
        d: next.iter().flat_map(|v| v.bits.clone()).collect(),
        o: Vec::new(),
        input_ports,
        output_ports: Vec::new(),
        init: init.bits.first().copied(),
    })
    .map_err(|e| e.to_string())
}

impl TransitionSystem for WarrantSystem {
    fn transition(&self) -> &Transition {
        &self.transition
    }

    fn identity(&self) -> Result<SystemIdentity, Failure> {
        // VER04y 7.1: the digest field of a Warrant row is the document's own bytes.
        let digest = format!("warrant:{}", sha256_hex(self.source.as_bytes()));
        Ok(SystemIdentity {
            netlist: digest.clone(),
            module: MODULE.to_string(),
            module_sha: digest,
        })
    }

    fn rules(&self) -> SystemRules {
        SystemRules {
            requires_reset: false,
        }
    }

    fn controls<'s>(&'s self, scope: &ControlScope<'_>) -> Vec<Control<'s>> {
        if !self.controls {
            return Vec::new();
        }
        let list: &[sabotage::Sabotage] = match scope.form {
            Form::Init => &sabotage::INIT,
            _ => &sabotage::STEP,
        };
        list.iter()
            .take(scope.max_candidates)
            .map(|&m| Control {
                id: m.id.to_string(),
                description: m.what.to_string(),
                reset_network: false,
                make: Box::new(move || {
                    let source = m.apply(&self.source).map_err(Failure::Internal)?;
                    Ok(Box::new(WarrantSystem {
                        transition: build(&source).map_err(Failure::Internal)?,
                        source,
                        controls: false,
                    }) as Box<dyn TransitionSystem>)
                }),
            })
            .collect()
    }

    fn replay(&self) -> Option<&dyn Replay> {
        Some(self)
    }
}

impl Replay for WarrantSystem {
    fn run(&self, s: &[bool], is: &[Vec<bool>]) -> Result<ClockRun, Failure> {
        if s.len() != STATE_BITS {
            return Err(Failure::Internal("replay: wrong state width".to_string()));
        }
        let mut state = unpack(&STATE, s);
        let (mut states, mut outs) = (Vec::new(), Vec::new());
        for i in is {
            state = interpret_step(&self.source, &state, &unpack(&INPUTS, i))
                .map_err(Failure::Internal)?;
            states.push(pack(&STATE, &state));
            outs.push(Vec::new());
        }
        Ok((states, outs))
    }

    fn init(&self, s: &[bool]) -> Result<bool, Failure> {
        interpret_init(&self.source, &unpack(&STATE, s)).map_err(Failure::Internal)
    }

    fn name(&self) -> &str {
        "the Warrant interpreter"
    }
}
