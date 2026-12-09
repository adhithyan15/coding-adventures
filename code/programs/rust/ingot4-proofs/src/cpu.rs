//! # The whole-CPU receipt: `receipts/cpu.txt`
//!
//! The block claims (`blocks.txt`) say each block is right alone. This receipt says the CPU is
//! right: for every state of the netlist that is on an instruction boundary and satisfies the
//! stack-pointer invariant, one or two clocks equal one step of the ISA model
//! (`cpu_spec.rs` has the picture and the abstraction). It is a separate receipt because it has
//! its own, **tighter, measured budget** ([`limits`]): the header of a receipt prints the budget
//! it was generated under, and the block receipt's header must not change.
//!
//! For each PC width (8, the Tiny Tapeout profile, and 12, the architectural one) there are
//! three claims, emitted together or not at all (VER18 8.8, the citation closure):
//!
//! ```text
//!   gate/ingot4/cpu-w8/inv/stack-ptr    invariant   pointer != 3, 1-induction: rows /base and /step
//!   gate/ingot4/cpu-w8/reset            reset, 2nd  one reset clock reaches Boundary, Inv and Init_A
//!                                       form        (cites nothing; cited by the refinement)
//!   gate/ingot4/cpu-w8/refine           refine      K = 2, cites the three rows above
//! ```
//!
//! The refinement is **monolithic** (one miter over all 512 `(halted, first byte)` patterns and
//! every state): VER18 11.2's opcode-class split is the fallback when the miter does not fit
//! the budget, and it fits (see the README for the measured numbers), so the cases are not used.
//!
//! The invariant is established on **this** netlist even though `gate/ingot4/inv/stack-ptr-w8` already
//! proves the same statement about the stack module: the engine's citation rule (VER18 8.8)
//! requires a cited invariant to be a claim about the same netlist, with the same predicate
//! edges.

use crate::cpu_spec::{CpuParts, CPU_RST, MACHINE_SRC};
use hnl_flat::{from_netlist, FlatNetlist};
use hw_proof::{Claim, Failure, Generated, Job, Limits, Refinement};
use ingot4_netlist::build_top;

/// The chip name (the same as the block receipt's: ids are `gate/ingot4/...`).
pub const CHIP: &str = crate::CHIP;

/// The receipt, relative to the program directory.
pub const DEFAULT_RECEIPT: &str = "receipts/cpu.txt";

/// The PC widths with a whole-CPU claim.
pub const WIDTHS: [usize; 2] = [8, 12];

/// The claim id prefix of the CPU at PC width `w`.
pub fn cpu_id(w: usize) -> String {
    format!("gate/ingot4/cpu-w{w}")
}

/// The id of the stack-pointer invariant of the CPU at width `w`.
pub fn inv_id(w: usize) -> String {
    format!("{}/inv/stack-ptr", cpu_id(w))
}

/// The id of the second-form reset claim of the CPU at width `w`.
pub fn reset_id(w: usize) -> String {
    format!("{}/reset", cpu_id(w))
}

/// The id of the refinement claim of the CPU at width `w`.
pub fn refine_id(w: usize) -> String {
    format!("{}/refine", cpu_id(w))
}

/// The budgets of the CPU receipt: the **measured need** plus a margin, not the route budget's
/// ceilings (VER18 11.1 "tighten limits to need"). The numbers are in the README; each is at
/// most about twice what the largest claim used.
pub fn limits() -> Limits {
    Limits {
        max_conflicts: 10_000,
        max_check_work: 1 << 27,
        enum_bits: 8,
        max_ands: 1 << 13,
        max_refine_ands: 1 << 13,
        max_candidates: 80,
        max_conjuncts: 1,
        max_bmc_depth: 1,
        max_state_bits: 160,
        max_refine_k: 2,
        max_obs_ports: 3,
        max_cases: 1,
        max_refine_ports: 5,
        max_refine_solves: 200,
    }
}

/// The two flat CPU netlists.
#[derive(Clone, Debug)]
pub struct Cpus {
    /// `ingot4_top_w8`.
    pub w8: FlatNetlist,
    /// `ingot4_top_w12`.
    pub w12: FlatNetlist,
}

fn flat_top(w: usize) -> Result<FlatNetlist, String> {
    let nl = build_top(w).map_err(|e| format!("cpu netlist w{w}: {e:?}"))?;
    from_netlist(&nl).map_err(|e| format!("cpu netlist w{w}: {e:?}"))
}

impl Cpus {
    /// Build both netlists (hierarchical, then flattened).
    pub fn build() -> Result<Cpus, String> {
        Ok(Cpus {
            w8: flat_top(8)?,
            w12: flat_top(12)?,
        })
    }

    /// The netlist of width `w`.
    pub fn at(&self, w: usize) -> Option<&FlatNetlist> {
        match w {
            8 => Some(&self.w8),
            12 => Some(&self.w12),
            _ => None,
        }
    }
}

/// What the claims of the CPU borrow: one [`CpuParts`] per width.
pub struct CpuSpecs {
    /// The parts at `W = 8`.
    pub w8: CpuParts,
    /// The parts at `W = 12`.
    pub w12: CpuParts,
}

impl CpuSpecs {
    /// Resolve the layout of each netlist and build the machines.
    pub fn new(cpus: &Cpus) -> Result<CpuSpecs, String> {
        Ok(CpuSpecs {
            w8: CpuParts::new(&cpus.w8)?,
            w12: CpuParts::new(&cpus.w12)?,
        })
    }
}

impl CpuSpecs {
    /// The refinement of each width (`K = 2`), in [`WIDTHS`] order. The claims borrow them, so
    /// the caller owns them for as long as the jobs live.
    pub fn refinements(&self) -> [Refinement<'_>; 2] {
        [self.w8.refinement(), self.w12.refinement()]
    }
}

/// The three claims of one width, in receipt order: the invariant (base and step rows), the
/// second-form reset, the refinement.
pub fn jobs_at<'a>(
    w: usize,
    net: &'a FlatNetlist,
    parts: &'a CpuParts,
    r: &'a Refinement<'a>,
) -> Vec<Job<'a>> {
    let inv: Claim<'a> = Claim::invariant(&inv_id(w), MACHINE_SRC, &CPU_RST)
        .with_predicate(&parts.ptr)
        .into();
    vec![
        Job { claim: inv, net },
        Job {
            claim: Claim::reset_second_form_of(&reset_id(w), r),
            net,
        },
        Job {
            claim: Claim::refine(&refine_id(w), r, &inv_id(w), &reset_id(w)),
            net,
        },
    ]
}

/// The jobs, in receipt order: `W = 8`, then `W = 12`.
pub fn jobs<'a>(
    cpus: &'a Cpus,
    specs: &'a CpuSpecs,
    refs: &'a [Refinement<'a>; 2],
) -> Vec<Job<'a>> {
    let mut out = jobs_at(8, &cpus.w8, &specs.w8, &refs[0]);
    out.extend(jobs_at(12, &cpus.w12, &specs.w12, &refs[1]));
    out
}

/// Run every CPU claim and render the receipt.
pub fn generate(cpus: &Cpus, specs: &CpuSpecs) -> Result<Generated, Failure> {
    let refs = specs.refinements();
    let all = jobs(cpus, specs, &refs);
    let out = hw_proof::gen(CHIP, &limits(), &all);
    drop(all);
    out
}

/// Regenerate everything and compare with `committed` byte for byte (the engine's `check`).
pub fn check_bytes(cpus: &Cpus, specs: &CpuSpecs, committed: &[u8]) -> Result<Generated, Failure> {
    let Ok(text) = std::str::from_utf8(committed) else {
        return Err(Failure::finding(
            hw_proof::Code::Hw09,
            "the committed receipt is not UTF-8 text, so it cannot be the receipt this program writes",
        ));
    };
    let refs = specs.refinements();
    let all = jobs(cpus, specs, &refs);
    let out = hw_proof::check(CHIP, &limits(), &all, text);
    drop(all);
    out
}
