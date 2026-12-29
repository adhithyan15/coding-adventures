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
//! five claims, six rows, emitted together or not at all (VER18 8.8, the citation closure):
//!
//! ```text
//!   gate/ingot4/cpu-w8/inv/stack-ptr    invariant   pointer != 3, 1-induction: rows /base and /step
//!   gate/ingot4/cpu-w8/reset            reset, 2nd  one reset clock reaches Boundary, Inv and Init_A
//!                                       form        (cites nothing; cited by the refinement)
//!   gate/ingot4/cpu-w8/refine           refine      K = 2, cites the three rows above
//!   gate/ingot4/cpu-w8/reset-all        reset, 1st  one reset clock clears EVERY flop (IR included)
//!                                       form        (PF46d section 7; cited by nobody)
//!   gate/ingot4/cpu-w8/dbg              comb-equiv  the debug pin, on the netlist with its flops
//!                                                   cut to inputs (`cpu_dbg.rs`)
//! ```
//!
//! The last two exist because the refinement is silent about two things: it does not see the
//! reset value of the instruction register (a don't-care in substance, justified by the refine
//! row), and it does not compare `dbg` (a pin that reads the same clock's ROM byte).
//!
//! The refinement is **monolithic** (one miter over all 512 `(halted, first byte)` patterns and
//! every state): VER18 11.2's opcode-class split is the fallback when the miter does not fit
//! the budget, and it fits (see the README for the measured numbers), so the cases are not used.
//!
//! The invariant is established on **this** netlist even though `gate/ingot4/inv/stack-ptr-w8` already
//! proves the same statement about the stack module: the engine's citation rule (VER18 8.8)
//! requires a cited invariant to be a claim about the same netlist, with the same predicate
//! edges.

use crate::cpu_dbg::{dbg_claim, dbg_cut, DbgSpec};
use crate::cpu_spec::{CpuParts, CPU_RST, MACHINE_SRC};
use crate::reset_spec::zero_init;
use gate_netlist_format::Netlist;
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
        max_obs_ports: 4,
        max_cases: 1,
        max_refine_ports: 5,
        max_refine_solves: 200,
    }
}

/// The flat CPU netlists, and the same two with their state cut for the `dbg` claim.
#[derive(Clone, Debug)]
pub struct Cpus {
    /// `ingot4_top_w8`.
    pub w8: FlatNetlist,
    /// `ingot4_top_w12`.
    pub w12: FlatNetlist,
    /// [`dbg_cut`] of `w8`.
    pub dbg8: FlatNetlist,
    /// [`dbg_cut`] of `w12`.
    pub dbg12: FlatNetlist,
}

/// The hierarchical source of the CPU top at width `w` (`ingot4_top_w<w>`).
pub fn top_source(w: usize) -> Result<Netlist, String> {
    build_top(w).map_err(|e| format!("cpu netlist w{w}: {e:?}"))
}

/// The flat CPU top at width `w`.
pub fn flat_top(w: usize) -> Result<FlatNetlist, String> {
    from_netlist(&top_source(w)?).map_err(|e| format!("cpu netlist w{w}: {e:?}"))
}

impl Cpus {
    /// Build both netlists (hierarchical, then flattened).
    pub fn build() -> Result<Cpus, String> {
        let (w8, w12) = (flat_top(8)?, flat_top(12)?);
        Ok(Cpus {
            dbg8: dbg_cut(&w8)?,
            dbg12: dbg_cut(&w12)?,
            w8,
            w12,
        })
    }
}

/// What the claims of the CPU borrow: one [`CpuParts`] per width.
pub struct CpuSpecs {
    /// The parts at `W = 8`.
    pub w8: CpuParts,
    /// The parts at `W = 12`.
    pub w12: CpuParts,
    /// The `dbg` specification at `W = 8`.
    pub dbg8: DbgSpec,
    /// The `dbg` specification at `W = 12`.
    pub dbg12: DbgSpec,
}

impl CpuSpecs {
    /// Resolve the layout of each netlist and build the machines.
    pub fn new(cpus: &Cpus) -> Result<CpuSpecs, String> {
        let (w8, w12) = (CpuParts::new(&cpus.w8)?, CpuParts::new(&cpus.w12)?);
        Ok(CpuSpecs {
            dbg8: DbgSpec::of(&w8.layout),
            dbg12: DbgSpec::of(&w12.layout),
            w8,
            w12,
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

/// The id of the first-form reset claim (every flop cleared) of the CPU at width `w`.
pub fn reset_all_id(w: usize) -> String {
    format!("{}/reset-all", cpu_id(w))
}

/// The first-form reset claim of one width: from **any** state, one clock with `rst` high
/// leaves every one of the netlist's flops at 0, `IR` included (PF46d section 7).
pub fn reset_all_claim(w: usize, flops: usize) -> Claim<'static> {
    Claim::reset(
        &reset_all_id(w),
        include_str!("reset_spec.rs"),
        &CPU_RST,
        &zero_init(flops),
    )
}

/// The claims of one width, in receipt order: the invariant (base and step rows), the
/// second-form reset, the refinement, the first-form reset of every flop, and the `dbg`
/// claim (on `cut`, the netlist with its state cut).
pub fn jobs_at<'a>(
    w: usize,
    net: &'a FlatNetlist,
    cut: (&'a FlatNetlist, &'a DbgSpec),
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
        Job {
            claim: reset_all_claim(w, net.flops.len()),
            net,
        },
        Job {
            claim: dbg_claim(w, cut.1),
            net: cut.0,
        },
    ]
}

/// The jobs, in receipt order: `W = 8`, then `W = 12`.
pub fn jobs<'a>(
    cpus: &'a Cpus,
    specs: &'a CpuSpecs,
    refs: &'a [Refinement<'a>; 2],
) -> Vec<Job<'a>> {
    let mut out = jobs_at(8, &cpus.w8, (&cpus.dbg8, &specs.dbg8), &specs.w8, &refs[0]);
    out.extend(jobs_at(
        12,
        &cpus.w12,
        (&cpus.dbg12, &specs.dbg12),
        &specs.w12,
        &refs[1],
    ));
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
