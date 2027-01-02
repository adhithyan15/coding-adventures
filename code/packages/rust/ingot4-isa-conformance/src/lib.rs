//! # ingot4-isa-conformance
//!
//! Independent validation of the Ingot-4 ISA model (`ingot4-isa`), assurance slice A7 part 1
//! (issue #22230, epic #22223), for the claim `gate.isa-model.matches-oracles`.
//!
//! The model is today checked only against two simulators written in this repository
//! (`intel4004-simulator`, `intel4004-gatelevel`) and the netlist (`ingot4-oracles`).  This
//! crate adds evidence that does not come from code written alongside the model:
//!
//! 1. **Conformance vectors** (`code/specs/data/ingot4/isa-vectors/*.txt`): hand-written from
//!    the PF46 instruction table, each one "initial state, instruction bytes, expected next
//!    state", with the spec section cited in the vector.  [`runner`] executes every vector on
//!    the model, on both 4004 oracles and on the netlist and reports each disagreement.
//! 2. **Spec-derived property tests** (`tests/spec_properties.rs`): the rules PF46 states
//!    (carry and borrow, every `JCN` condition, the 3-deep stack wrap, `FIM` pairs, `PC` width
//!    ...), with expected values computed from the spec's formulas in the test itself, never
//!    from the model.
//! 3. **A coverage check computed from the spec**: [`spec_table`] reads the opcode list out of
//!    the PF46 markdown, and a test fails if any of the 21 opcodes has no vector.
//!
//! ```text
//!   PF46 text --hand-written--> vectors / properties --> model, sim, gate, netlist
//!        |                                                  (all must reproduce them)
//!        +--parsed--> opcode list --> "every opcode has a vector"
//! ```
//!
//! Rung of evidence: **tested**.  Nothing here is a proof.

#![forbid(unsafe_code)]

/// The sealed capability witness generated from `required_capabilities.json`.
pub mod capabilities;
pub mod machine;
pub mod runner;
pub mod spec_table;
pub mod vector;

/// The vector files, embedded at compile time: `(file name, text)`.
pub const VECTOR_FILES: [(&str, &str); 6] = [
    (
        "arithmetic.txt",
        include_str!("../../../../specs/data/ingot4/isa-vectors/arithmetic.txt"),
    ),
    (
        "accumulator.txt",
        include_str!("../../../../specs/data/ingot4/isa-vectors/accumulator.txt"),
    ),
    (
        "registers.txt",
        include_str!("../../../../specs/data/ingot4/isa-vectors/registers.txt"),
    ),
    (
        "control.txt",
        include_str!("../../../../specs/data/ingot4/isa-vectors/control.txt"),
    ),
    (
        "stack.txt",
        include_str!("../../../../specs/data/ingot4/isa-vectors/stack.txt"),
    ),
    (
        "edges.txt",
        include_str!("../../../../specs/data/ingot4/isa-vectors/edges.txt"),
    ),
];

/// Parse every embedded vector file.
pub fn load_vectors() -> Result<Vec<vector::Vector>, vector::ParseError> {
    let mut all = Vec::new();
    for (name, text) in VECTOR_FILES {
        all.extend(vector::parse(name, text)?);
    }
    Ok(all)
}
