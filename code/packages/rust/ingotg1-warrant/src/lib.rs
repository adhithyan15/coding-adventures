//! # ingotg1-warrant: the Ingot-G1 lane as a Warrant machine (GPU00 slice G1-12)
//!
//! `warrant/ingotg1-lane.warrant` states, in the Warrant machine profile (VER04y), what **one
//! lane** of the GPU does in one clock. This crate checks that statement against the Rust lane
//! model of `ingotg1-isa`, for **every** state and input, with one miter:
//!
//! ```text
//!   Warrant document                                     ingotg1-isa
//!   step, init  --lower (warrant-bitblast)--> AIG        array_step (BvDomain)
//!                          \                              /
//!                           +--- hw-proof refine driver --+
//!                                (one clock, abs = identity)
//!                                       |
//!                                  CNF --cdcl-sat--> DRAT --drat-check--> receipts/machine.txt
//! ```
//!
//! ## What is claimed, and what is not
//!
//! Two rows, both `checked` (a DRAT certificate replayed by `drat-check`):
//!
//! * `gate/ingotg1/isa-model/warrant-lane/init`: every initial state of the machine is the
//!   Rust model's reset image;
//! * `.../refine`: from any of the `2^46` states and `2^36` inputs, one step of the machine
//!   and one step of the model give the same state.
//!
//! The driver calls its second row `refine`; here it is an **equality of two models**. It is
//! **not** obligation P9 of GPU00 section 7.2 (the netlist `ig1_lane` refines the machine):
//! no netlist is read, and P9 is recorded `pending` in the spec. The reasons are in the
//! README. `checked` rests on the encoder, the lowering and the checker (VER04y 7.6).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod backend;
pub mod document;
pub mod layout;
pub mod rust_model;
pub mod sabotage;
pub mod system;

use hw_proof::{AbsMap, Claim, Failure, Limits, Refinement, Report};

use crate::layout::STATE;
use crate::rust_model::RustLane;
use crate::system::WarrantSystem;

/// The claim id (the rows are `<id>/init` and `<id>/refine`).
pub const CLAIM_ID: &str = "gate/ingotg1/isa-model/warrant-lane";

/// The committed receipt.
pub const RECEIPT: &str = include_str!("../receipts/machine.txt");

/// The text the `spec` column of the rows hashes: the Rust model and its adapter.
const SPEC_SOURCE: &str = concat!(
    include_str!("../../ingotg1-isa/src/step.rs"),
    include_str!("rust_model.rs")
);

/// The solver and graph budgets.
pub fn limits() -> Limits {
    Limits {
        max_refine_ands: 1 << 17,
        ..Limits::default()
    }
}

/// The identity abstraction map: field by field, the same bits.
fn abs_map() -> AbsMap {
    let mut map = AbsMap::new();
    let mut at = 0;
    for (name, w) in STATE {
        map = map.field_range(name, at, w);
        at += w;
    }
    map
}

/// Run the claim over the machine of `source`: `Ok` only if both rows pass every gate
/// (UNSAT, certificate accepted, controls SAT and replayed).
pub fn prove_machine(source: &str) -> Result<Report, Failure> {
    let system = WarrantSystem::new(source)?;
    let machine = RustLane;
    let refinement = Refinement::new(&machine, SPEC_SOURCE, 1).abs(abs_map());
    let claim = Claim::refine_of_system(CLAIM_ID, &refinement);
    hw_proof::prove_system(&claim, &system, &limits())
}

/// The receipt text for the committed document: deterministic byte for byte.
pub fn generate() -> Result<String, Failure> {
    render(&prove_machine(document::DOCUMENT)?)
}

fn render(report: &Report) -> Result<String, Failure> {
    let l = limits();
    let mut text = format!(
        "hw-proof 1\nchip ingotg1\nbudget route conflicts {} check-work {}\nenum-bits {}\n",
        l.max_conflicts, l.max_check_work, l.enum_bits
    );
    for row in &report.rows {
        text.push_str(&row.render()?);
        text.push('\n');
    }
    text.push_str("end\n");
    Ok(text)
}

/// Regenerate the receipt and compare it with `committed`, byte for byte (`HW09` otherwise).
pub fn check(committed: &str) -> Result<(), Failure> {
    hw_proof::compare(committed, &generate()?)
}
