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
//! has one output port, called `"result"`; slice 6 flattens aggregates into names
//! such as `state.pc`.
//!
//! ## Budgets, checked before the work they bound
//!
//! ```text
//!   max_input_bits   checked BEFORE the first input is created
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
use coding_adventures_warrant_grammar::parser::{Declaration, WarrantFile};

use crate::circuit::AigBackend;
use crate::error::{BlastError, BudgetKind};
use crate::lower::{ceilings, lower, signature, LowerLimits};

/// The four budgets of VER04w section 12.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlastLimits {
    /// `Aig::and_calls`, the work of building the circuit.
    pub max_ands: u64,
    /// Total input bits over every parameter.
    pub max_input_bits: u32,
    /// Expression nodes visited, inlined bodies included.
    pub max_lower_nodes: u64,
    /// Lowering depth, one counter across call boundaries.
    pub max_depth: u32,
}

impl Default for BlastLimits {
    fn default() -> Self {
        Self {
            max_ands: ceilings::DEFAULT_MAX_ANDS,
            max_input_bits: ceilings::DEFAULT_MAX_INPUT_BITS,
            max_lower_nodes: ceilings::MAX_LOWER_NODES,
            max_depth: ceilings::MAX_LOWER_DEPTH,
        }
    }
}

impl BlastLimits {
    /// Refuse a limit above its ceiling (`W0813`).
    pub fn validate(&self) -> Result<(), BlastError> {
        if self.max_ands > ceilings::MAX_ANDS {
            return Err(BlastError::budget("", BudgetKind::LimitAboveCeiling, ceilings::MAX_ANDS, (0, 0)));
        }
        if self.max_input_bits > ceilings::MAX_INPUT_BITS {
            return Err(BlastError::budget(
                "",
                BudgetKind::LimitAboveCeiling,
                u64::from(ceilings::MAX_INPUT_BITS),
                (0, 0),
            ));
        }
        self.lowering().validate()
    }

    /// The two limits the lowering enforces itself.
    pub fn lowering(&self) -> LowerLimits {
        LowerLimits { max_nodes: self.max_lower_nodes, max_depth: self.max_depth }
    }
}

/// A named group of AIG edges, least significant bit first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    /// The parameter name, or `"result"`.
    pub name: String,
    /// The bits of the port.
    pub bits: BitVec,
}

/// A blasted model: the graph and its ports.
#[derive(Debug, Clone)]
pub struct Blasted {
    /// The and-inverter graph.  Its inputs are numbered in port order.
    pub aig: Aig,
    /// One port per parameter, in declaration order.
    pub inputs: Vec<Port>,
    /// The result port(s).
    pub outputs: Vec<Port>,
}

impl Blasted {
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

    /// Evaluate the circuit on ONE assignment: `args` gives each parameter's integer
    /// value in declaration order, and the result is each output port's integer
    /// value.  `None` if the count is wrong or a value does not fit its port.
    ///
    /// ```text
    ///   nibble sum_of(9, 8, 1) -> [2]     (9 + 8 + 1 = 18 = 1 0010; low nibble 2)
    /// ```
    pub fn evaluate(&self, args: &[u32]) -> Option<Vec<u32>> {
        if args.len() != self.inputs.len() {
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
                    port.bits.bits.iter().enumerate().fold(0u32, |acc, (i, &edge)| {
                        acc | (u32::from(bit_blaster::aig::edge_value(&nodes, edge) & 1 == 1) << i)
                    })
                })
                .collect(),
        )
    }
}

/// Blast the model `model` of `file`: one input port per parameter, one output port.
pub fn blast_model(
    file: &WarrantFile<'_>,
    checked: &CheckedWarrantModule,
    model: &str,
    limits: BlastLimits,
) -> Result<Blasted, BlastError> {
    limits.validate()?;
    let decl = file
        .declarations
        .iter()
        .find_map(|d| match d {
            Declaration::Model(m) if m.name == model && m.body.is_some() => Some(m),
            _ => None,
        })
        .ok_or_else(|| BlastError::unknown_model(model))?;
    let sig = signature(checked, decl)?;

    // Input bits are bounded BEFORE the first input is created.
    let total: u64 = sig.params.iter().map(|(_, ty)| u64::from(ty.width())).sum();
    if total > u64::from(limits.max_input_bits) {
        return Err(BlastError::budget(
            model,
            BudgetKind::InputBits,
            u64::from(limits.max_input_bits),
            decl.span,
        ));
    }

    let mut backend = AigBackend::new(limits.max_ands);
    let mut inputs = Vec::with_capacity(sig.params.len());
    let mut args = Vec::with_capacity(sig.params.len());
    for (name, ty) in &sig.params {
        let bits = backend.input(ty.width());
        args.push(bits.clone());
        inputs.push(Port { name: name.clone(), bits });
    }
    let out = lower(&mut backend, file, checked, model, &args, limits.lowering())?;
    Ok(Blasted {
        aig: backend.into_aig(),
        inputs,
        outputs: vec![Port { name: "result".to_string(), bits: out }],
    })
}
