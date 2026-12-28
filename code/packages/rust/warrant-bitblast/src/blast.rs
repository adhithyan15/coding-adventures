//! # `blast_model`: a whole model as an and-inverter graph (VER04w 8.2)
//!
//! [`blast_model`] is the front door.  It takes the parsed document, the checker's
//! verdict on it and the name of a model, and returns a [`Blasted`]: an
//! [`Aig`](bit_blaster::aig::Aig) with one named input port per parameter and one
//! output port, ready for [`Aig::simulate`](bit_blaster::aig::Aig::simulate) or a
//! miter.
//!
//! ```text
//!   warrant nibble_alu v1 profile hardware
//!     model sum_of(a: Nibble, b: Nibble, cin: Bool) -> Nibble = ...
//!
//!   blast_model(file, checked, "sum_of", BlastLimits::default())
//!
//!        inputs (declaration order, each least significant bit first)
//!          a    : 4 bits  -> AIG inputs 0..4
//!          b    : 4 bits  -> AIG inputs 4..8
//!          cin  : 1 bit   -> AIG input  8
//!        output
//!          result : 4 bits
//! ```
//!
//! Port order is **by name, never by position**: tests and #20811 look a port up by
//! its name ([`Blasted::input`], [`Blasted::output`]).  A model with a scalar result
//! has one output port, called `"result"`.
//!
//! ## Records and tuples: one port per leaf (VER04y 3.6)
//!
//! ```text
//!   record St(acc: Bits<4>, cy: Bool)
//!   model step(s: St, x: Bits<4>) -> St = ...
//!
//!        port          width   offset (within its parameter or the result)
//!   in   s.acc         4       0
//!        s.cy          1       4
//!        x             4       0
//!   out  result.acc    4       0
//!        result.cy     1       4
//! ```
//!
//! A parameter of aggregate type becomes `<param>.<path>`, an aggregate result
//! `result.<path>`; `<path>` is the dot-joined canonical leaf path.  Ports are in
//! declaration order, depth first; [`Port::offset`] is where the leaf's least
//! significant bit sits in the flat vector of its parameter or result.
//!
//! ## Budgets, checked before the work they bound
//!
//! ```text
//!   max_input_bits   checked BEFORE the first layout or input is created
//!                    (default / ceiling: 64 / 160 in `profile hardware`,
//!                    256 / 512 in `profile machine`, chosen from `file.profile`)
//!   max_lower_nodes  checked before each node is lowered           (lower.rs)
//!   max_depth        one counter for the whole lowering            (lower.rs)
//!   max_ands         Aig::and_calls, checked after each node       (circuit.rs)
//! ```
//!
//! Every default and ceiling is in [`crate::lower::ceilings`].  A limit above its
//! ceiling is refused with `W0813` (detail "limit above its ceiling"), never clamped.

use bit_blaster::aig::Aig;
use bit_blaster::bv::BitVec;
use coding_adventures_warrant_grammar::checker::CheckedWarrantModule;
use coding_adventures_warrant_grammar::parser::{Declaration, Profile, WarrantFile};

use crate::circuit::AigBackend;
use crate::error::{BlastError, BudgetKind};
use crate::lower::{ceilings, lower_flat, signature, LeafPort, LowerLimits};
use crate::shape::TypeTable;

/// The four budgets of VER04w section 12.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlastLimits {
    /// `Aig::and_calls`, the work of building the circuit.
    pub max_ands: u64,
    /// Total input bits over every parameter.  `None` is the default of the
    /// document's profile (VER04y 9).
    pub max_input_bits: Option<u32>,
    /// Expression nodes visited, inlined bodies included, plus one per leaf of an
    /// aggregate `==` or `if`.
    pub max_lower_nodes: u64,
    /// Lowering depth, one counter across call boundaries.
    pub max_depth: u32,
}

impl Default for BlastLimits {
    fn default() -> Self {
        Self {
            max_ands: ceilings::DEFAULT_MAX_ANDS,
            max_input_bits: None,
            max_lower_nodes: ceilings::MAX_LOWER_NODES,
            max_depth: ceilings::MAX_LOWER_DEPTH,
        }
    }
}

impl BlastLimits {
    /// Refuse a limit above its ceiling (`W0813`).  The ceiling of
    /// `max_input_bits` is chosen from the document's `profile`, which the caller
    /// takes from the file, not from its own wishes: [`blast_model`] passes
    /// `file.profile`.
    ///
    /// ```text
    ///   profile      default   ceiling
    ///   hardware     64        160
    ///   machine      256       512
    /// ```
    pub fn validate(&self, profile: Profile) -> Result<(), BlastError> {
        if self.max_ands > ceilings::MAX_ANDS {
            return Err(BlastError::budget(
                "",
                BudgetKind::LimitAboveCeiling,
                ceilings::MAX_ANDS,
                (0, 0),
            ));
        }
        let ceiling = match profile {
            Profile::Machine => ceilings::MAX_INPUT_BITS_MACHINE,
            _ => ceilings::MAX_INPUT_BITS,
        };
        if self.max_input_bits.is_some_and(|bits| bits > ceiling) {
            return Err(BlastError::budget(
                "",
                BudgetKind::LimitAboveCeiling,
                u64::from(ceiling),
                (0, 0),
            ));
        }
        self.lowering().validate()
    }

    /// The input-bit budget in force for a document of `profile`.
    pub fn input_bit_limit(&self, profile: Profile) -> u32 {
        self.max_input_bits.unwrap_or(match profile {
            Profile::Machine => ceilings::DEFAULT_MAX_INPUT_BITS_MACHINE,
            _ => ceilings::DEFAULT_MAX_INPUT_BITS,
        })
    }

    /// The two limits the lowering enforces itself.
    pub fn lowering(&self) -> LowerLimits {
        LowerLimits {
            max_nodes: self.max_lower_nodes,
            max_depth: self.max_depth,
        }
    }
}

/// A named group of AIG edges, least significant bit first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    /// The parameter name or `"result"`, followed by `.<path>` for a leaf of a
    /// record or tuple.
    pub name: String,
    /// The bits of the port.
    pub bits: BitVec,
    /// The flat index of the port's bit 0 within its parameter or result; `0` for
    /// a scalar.
    pub offset: u32,
}

/// A blasted model: the graph and its ports.
///
/// The fields are private: [`Blasted::evaluate`] relies on the ports describing the graph
/// (input widths summing to the graph's inputs, every output edge a node of the graph), which
/// only [`blast_model`] establishes.  Read them through [`Blasted::aig`],
/// [`Blasted::inputs`] and [`Blasted::outputs`].  `evaluate` re-checks that agreement and
/// refuses (`None`) rather than panic, so even a value built some other way inside the crate
/// cannot make it index out of bounds.
#[derive(Debug, Clone)]
pub struct Blasted {
    aig: Aig,
    inputs: Vec<Port>,
    outputs: Vec<Port>,
}

/// The widest port `evaluate` can carry: its values are `u32`.
const MAX_EVAL_PORT_BITS: usize = 32;

impl Blasted {
    /// The and-inverter graph.  Its inputs are numbered in port order.
    pub fn aig(&self) -> &Aig {
        &self.aig
    }

    /// One port per input leaf: parameters in declaration order, and the leaves of
    /// each depth first.
    pub fn inputs(&self) -> &[Port] {
        &self.inputs
    }

    /// The result port(s).
    pub fn outputs(&self) -> &[Port] {
        &self.outputs
    }

    /// Do the ports describe the graph?  The invariant `blast_model` establishes and
    /// `evaluate` depends on.
    fn ports_agree_with_graph(&self) -> bool {
        self.inputs
            .iter()
            .all(|p| p.bits.width() <= MAX_EVAL_PORT_BITS)
            && self.input_bits() == self.aig.num_inputs()
            && self.outputs.iter().all(|p| {
                p.bits.width() <= MAX_EVAL_PORT_BITS
                    && p.bits.bits.iter().all(|e| e.node() < self.aig.num_nodes())
            })
    }

    /// The input port named `name`.
    pub fn input(&self, name: &str) -> Option<&Port> {
        self.inputs.iter().find(|p| p.name == name)
    }

    /// The output port named `name`.
    pub fn output(&self, name: &str) -> Option<&Port> {
        self.outputs.iter().find(|p| p.name == name)
    }

    /// The width of all input ports together, in bits.
    pub fn input_bits(&self) -> usize {
        self.inputs.iter().map(|p| p.bits.width()).sum()
    }

    /// Evaluate the circuit on ONE assignment: `args` gives each input port's integer
    /// value in port order, and the result is each output port's integer
    /// value.  `None` if the count is wrong, a value does not fit its port, or the ports do
    /// not describe the graph (never a panic).
    ///
    /// ```text
    ///   nibble sum_of(9, 8, 1) -> [2]     (9 + 8 + 1 = 18 = 1 0010; low nibble 2)
    /// ```
    pub fn evaluate(&self, args: &[u32]) -> Option<Vec<u32>> {
        if args.len() != self.inputs.len() || !self.ports_agree_with_graph() {
            return None;
        }
        let mut words = vec![0u64; self.aig.num_inputs()];
        let mut next = 0usize;
        for (port, value) in self.inputs.iter().zip(args) {
            let width = port.bits.width();
            if u64::from(*value) >> width != 0 {
                return None;
            }
            for i in 0..width {
                words[next + i] = u64::from((value >> i) & 1);
            }
            next += width;
        }
        let nodes = self.aig.simulate(&words);
        Some(
            self.outputs
                .iter()
                .map(|port| {
                    port.bits
                        .bits
                        .iter()
                        .enumerate()
                        .fold(0u32, |acc, (i, &edge)| {
                            acc | (u32::from(bit_blaster::aig::edge_value(&nodes, edge) & 1 == 1)
                                << i)
                        })
                })
                .collect(),
        )
    }
}

/// Blast the model `model` of `file`: one input port per input leaf, one output
/// port per result leaf.
pub fn blast_model(
    file: &WarrantFile<'_>,
    checked: &CheckedWarrantModule,
    model: &str,
    limits: BlastLimits,
) -> Result<Blasted, BlastError> {
    limits.validate(file.profile)?;
    let decl = file
        .declarations
        .iter()
        .find_map(|d| match d {
            Declaration::Model(m) if m.name == model && m.body.is_some() => Some(m),
            _ => None,
        })
        .ok_or_else(|| BlastError::unknown_model(model))?;
    let mut types = TypeTable::new(file, &checked.type_aliases);
    let sig = signature(&mut types, checked, decl)?;

    // Input bits are bounded BEFORE any layout or input is created.
    let limit = u64::from(limits.input_bit_limit(file.profile));
    if sig.input_bits() > limit {
        return Err(BlastError::budget(
            model,
            BudgetKind::InputBits,
            limit,
            decl.span,
        ));
    }
    let input_leaves = sig.input_leaves(model)?;
    let output_leaves = sig.output_leaves(model)?;

    let mut backend = AigBackend::new(limits.max_ands);
    let mut inputs = Vec::with_capacity(input_leaves.len());
    let mut args = Vec::with_capacity(input_leaves.len());
    for leaf in input_leaves {
        let bits = backend.input(leaf.width);
        args.push(bits.clone());
        inputs.push(port(leaf, bits));
    }
    let out = lower_flat(&mut backend, file, checked, model, &args, limits.lowering())?;
    let outputs = output_leaves
        .into_iter()
        .zip(out)
        .map(|(leaf, bits)| port(leaf, bits))
        .collect();
    Ok(Blasted {
        aig: backend.into_aig(),
        inputs,
        outputs,
    })
}

fn port(leaf: LeafPort, bits: BitVec) -> Port {
    Port {
        name: leaf.name,
        bits,
        offset: leaf.offset,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bit_blaster::aig::Edge;

    /// A graph with two inputs and one AND, and ports that describe it.
    fn well_formed() -> Blasted {
        let mut aig = Aig::new();
        let a = aig.input();
        let b = aig.input();
        let and = aig.and(a, b);
        Blasted {
            aig,
            inputs: vec![
                Port {
                    offset: 0,
                    name: "a".into(),
                    bits: BitVec { bits: vec![a] },
                },
                Port {
                    offset: 0,
                    name: "b".into(),
                    bits: BitVec { bits: vec![b] },
                },
            ],
            outputs: vec![Port {
                offset: 0,
                name: "result".into(),
                bits: BitVec { bits: vec![and] },
            }],
        }
    }

    #[test]
    fn a_well_formed_value_evaluates_and_exposes_its_parts() {
        let ok = well_formed();
        assert_eq!(ok.evaluate(&[1, 1]), Some(vec![1]));
        assert_eq!(ok.evaluate(&[1, 0]), Some(vec![0]));
        assert_eq!(ok.aig().num_inputs(), 2);
        assert_eq!(ok.inputs().len(), 2);
        assert_eq!(ok.outputs()[0].name, "result");
    }

    #[test]
    fn evaluate_refuses_ports_that_do_not_describe_the_graph() {
        // a port wider than the graph has inputs: would index past the end of the words
        let mut wide_input = well_formed();
        wide_input.inputs[0].bits = BitVec {
            bits: vec![Edge::FALSE; 5],
        };
        assert_eq!(wide_input.evaluate(&[0, 0]), None);

        // an input port dropped: the widths no longer sum to the graph's inputs
        let mut missing = well_formed();
        missing.inputs.pop();
        assert_eq!(missing.evaluate(&[1]), None);

        // an output edge naming a node the graph does not have
        let mut dangling = well_formed();
        // an edge from a bigger graph
        let mut other = Aig::new();
        let mut last = other.input();
        for _ in 0..8 {
            let i = other.input();
            last = other.and(last, i);
        }
        dangling.outputs[0].bits = BitVec { bits: vec![last] };
        assert_eq!(dangling.evaluate(&[1, 1]), None);

        // ports wider than the u32 values evaluate() speaks
        let mut huge_in = well_formed();
        huge_in.inputs[0].bits = BitVec {
            bits: vec![Edge::FALSE; 40],
        };
        assert_eq!(huge_in.evaluate(&[0, 0]), None);
        let mut huge_out = well_formed();
        huge_out.outputs[0].bits = BitVec {
            bits: vec![Edge::TRUE; 33],
        };
        assert_eq!(huge_out.evaluate(&[1, 1]), None);
    }
}
