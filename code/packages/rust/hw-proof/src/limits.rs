//! # Limits: the budgets of VER18 section 11.1, carried as a value
//!
//! The budget is the **route budget** of VOS30 section 8.6.1, as `vos-model-sat` uses it:
//!
//! ```text
//!   solver   50,000 conflicts
//!   checker  check_work at most 2^31 literal visits, under drat_check::Limits::default()
//! ```
//!
//! Section 11.1: *a budget MUST NOT be raised silently*. So [`Limits::validate`] refuses any
//! `max_conflicts` above 50,000 and any `max_check_work` above 2^31: there is no command-line
//! or API way to a bigger budget, only a specification change that adds a named class. A
//! smaller budget is allowed (a test wants conflict budget 0 to force `Unknown`) and prints as
//! `budget reduced` in a receipt header. The checker's own limits are not a field at all: they
//! are `drat_check::Limits::default()` at the one call site, never raised.
//!
//! ## What each field bounds
//!
//! | field | bounds | worst case when at its ceiling |
//! |---|---|---|
//! | `max_conflicts` | solver conflicts per solve | 50,000 |
//! | `max_check_work` | literal visits of `drat-check`, and separately of `lrat-check` (each against the same number) | 2^31 (the checker itself stops at 2^32) |
//! | `enum_bits` | AIG input bits (inputs and state) an enumeration may cover | 2^30 patterns, 2^24 words |
//! | `max_ands` | AND nodes of the miter AIG (impl + spec + miter) | 2^22, about 12.6M clauses |
//! | `max_candidates` | control candidates tried | 256 (VER18 section 7.2) |
//! | `max_conjuncts` | conjuncts of one invariant (2 rows, 2 controls each) | 32 |
//! | `max_bmc_depth` | `N` of a `bmc(N)` claim (N copies of the cut, N control solves) | 32 |
//! | `max_state_bits` | state bits a `reset` claim covers (one control solve per bit) | 1024 |
//! | `max_refine_k` | `K` of a `refine` claim (K copies of the cut, one clause group per clock) | 8 |
//! | `max_refine_ands` | AND nodes of the unrolled `refine` miter (K copies of the cut, the spec step, the cones) | 2^22 |
//! | `max_obs_ports` | netlist output ports a `refine` claim observes (one conjunct control each) | 64 |
//! | `max_cases` | specification classes a `refine` claim witnesses (one non-vacuity solve each) | 256 |
//! | `max_refine_ports` | output ports, and input ports, of a netlist a `refine` claim must classify | 4096 |
//! | `max_refine_solves` | solves one `refine` or second-form claim may need (non-vacuity witnesses, the proof, the first-kill candidates, one control per conjunct) | 4096 |
//!
//! One more bound is a constant, not a field, because nothing should ever want it larger:
//! [`MAX_ENUM_WORK`] caps the work of one enumeration, measured as 64-lane words times
//! (AND nodes + port bits + 1), plus 64 lanes of (port bits + input bits + 8) per word when a
//! native form is cross-checked. `enum_bits` alone does not bound time: 30 input bits are 2^24
//! words, and at `max_ands` = 2^19 that is about 10^13 node evaluations. A block within
//! `enum_bits` but over the work budget is simply not enumerated (the SAT path still runs, and
//! a claim that needs enumeration is refused with `HW10`); `enumerate` itself refuses it
//! (`HW01`) as a second line of defence.
//!
//! The miter is additionally refused before solving when its CNF has more variables than the
//! checker's default `max_vars` (2^20): the checker would reject the proof, so the obligation
//! is "too big" and the remedy is a better encoding (section 11.1), reported as `HW04` (a checker limit, VER18 6.5).

use crate::error::{Code, Failure};

/// The route budget's conflict bound (VOS30 8.6.1, VER18 11.1).
pub const ROUTE_MAX_CONFLICTS: u64 = 50_000;
/// The route budget's checker-work bound: 2^31 literal visits.
pub const ROUTE_MAX_CHECK_WORK: u64 = 1 << 31;
/// The largest enumeration: 30 AIG input bits (VER18 5.1, `MAX_ENUM_BITS`).
pub const MAX_ENUM_BITS: u32 = 30;
/// The most work one enumeration may do: 2^30 node evaluations of a 64-lane word (about a
/// second in a release build). Measured need: the largest enumeration in this crate's tests is a
/// 9-bit adder (2^3 words); the Ingot-4 block proofs enumerate at most 13 bits. A 12-bit
/// ripple adder (25 bits, about 10^8 work) fits; a 14-bit one (29 bits, about 1.7 * 10^9) does
/// not.
pub const MAX_ENUM_WORK: u64 = 1 << 30;
/// The most control candidates tried (VER18 7.2).
pub const MAX_CANDIDATES: usize = 256;
/// The hard ceiling of `max_ands`.
pub const MAX_ANDS_CEILING: usize = 1 << 22;
/// The most conjuncts one invariant may have (VER18 5.5). Each has two rows and two controls.
pub const MAX_CONJUNCTS: usize = 32;
/// The deepest `bmc(N)` (VER18 5.5). The unrolled graph is `N` copies of the cut, so
/// `max_ands` binds first for a big design; this bounds the control and witness work too.
pub const MAX_BMC_DEPTH: u32 = 32;
/// The most state bits a `reset` claim may cover: it has one spec-side control per state bit.
pub const MAX_STATE_BITS: usize = 1024;
/// The largest `K` of a `refine` claim (VER18 5.6). Ingot-4 has `K = 2`; the unrolled miter is
/// `K` copies of the cut, so `max_refine_ands` binds first for a big design.
pub const MAX_REFINE_K: u32 = 8;
/// The hard ceiling of `max_refine_ands`: the unrolled graph of a `refine` miter.
pub const MAX_REFINE_ANDS_CEILING: usize = 1 << 22;
/// The most output ports a `refine` claim may observe (memory ports and optional pins).
pub const MAX_OBS_PORTS: usize = 64;
/// The most specification classes a `refine` claim may witness (VER18 6.4 (ii)).
pub const MAX_CASES: usize = 256;
/// The most output ports a `refine` claim must classify (every port is named, so the claim's
/// own text grows with the netlist's port list; the structural scans are linear in it).
pub const MAX_REFINE_PORTS: usize = 4096;
/// The most solves one `refine` or second-form claim may need: the non-vacuity witnesses,
/// the proof, the first-kill candidates and one control per compared conjunct. Refused as
/// `HW01` before the first solve.
pub const MAX_REFINE_SOLVES: usize = 4096;

/// The budgets of one run. See the module documentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// At most this many solver conflicts per solve.
    pub max_conflicts: u64,
    /// At most this much checker work (literal visits).
    pub max_check_work: u64,
    /// Enumerate only when the AIG input bits are at most this many.
    pub enum_bits: u32,
    /// At most this many AND nodes in a miter AIG.
    pub max_ands: usize,
    /// At most this many control candidates are tried.
    pub max_candidates: usize,
    /// At most this many conjuncts in one invariant.
    pub max_conjuncts: usize,
    /// At most this deep a `bmc(N)`.
    pub max_bmc_depth: u32,
    /// At most this many state bits in a `reset` claim.
    pub max_state_bits: usize,
    /// At most this large a `K` in a `refine` claim.
    pub max_refine_k: u32,
    /// At most this many AND nodes in the unrolled graph of a `refine` miter.
    pub max_refine_ands: usize,
    /// At most this many observed output ports in a `refine` claim.
    pub max_obs_ports: usize,
    /// At most this many specification classes a `refine` claim witnesses.
    pub max_cases: usize,
    /// At most this many output ports, and this many input ports, in a netlist a `refine`
    /// claim (or its second form) classifies.
    pub max_refine_ports: usize,
    /// At most this many solves in one `refine` or second-form claim (counted before the first).
    pub max_refine_solves: usize,
}

impl Limits {
    /// The route budget of VER18 section 11.1.
    pub const ROUTE: Limits = Limits {
        max_conflicts: ROUTE_MAX_CONFLICTS,
        max_check_work: ROUTE_MAX_CHECK_WORK,
        enum_bits: MAX_ENUM_BITS,
        max_ands: 1 << 19,
        max_candidates: MAX_CANDIDATES,
        max_conjuncts: MAX_CONJUNCTS,
        max_bmc_depth: MAX_BMC_DEPTH,
        max_state_bits: MAX_STATE_BITS,
        max_refine_k: MAX_REFINE_K,
        max_refine_ands: 1 << 21,
        max_obs_ports: MAX_OBS_PORTS,
        max_cases: MAX_CASES,
        max_refine_ports: MAX_REFINE_PORTS,
        max_refine_solves: MAX_REFINE_SOLVES,
    };

    /// Refuse a limit above its ceiling (`HW01`). Called at the top of every public run.
    pub fn validate(&self) -> Result<(), Failure> {
        let over = |what: &str, got: u64, max: u64| {
            Err(Failure::finding(
                Code::Hw01,
                format!("limit {what} = {got} is above its ceiling {max}; a budget is raised only by a specification change"),
            ))
        };
        if self.max_conflicts > ROUTE_MAX_CONFLICTS {
            return over("max_conflicts", self.max_conflicts, ROUTE_MAX_CONFLICTS);
        }
        if self.max_check_work > ROUTE_MAX_CHECK_WORK {
            return over("max_check_work", self.max_check_work, ROUTE_MAX_CHECK_WORK);
        }
        if self.enum_bits > MAX_ENUM_BITS {
            return over(
                "enum_bits",
                u64::from(self.enum_bits),
                u64::from(MAX_ENUM_BITS),
            );
        }
        if self.max_ands > MAX_ANDS_CEILING {
            return over("max_ands", self.max_ands as u64, MAX_ANDS_CEILING as u64);
        }
        if self.max_candidates > MAX_CANDIDATES {
            return over(
                "max_candidates",
                self.max_candidates as u64,
                MAX_CANDIDATES as u64,
            );
        }
        if self.max_conjuncts > MAX_CONJUNCTS {
            return over(
                "max_conjuncts",
                self.max_conjuncts as u64,
                MAX_CONJUNCTS as u64,
            );
        }
        if self.max_bmc_depth > MAX_BMC_DEPTH {
            return over(
                "max_bmc_depth",
                u64::from(self.max_bmc_depth),
                u64::from(MAX_BMC_DEPTH),
            );
        }
        if self.max_state_bits > MAX_STATE_BITS {
            return over(
                "max_state_bits",
                self.max_state_bits as u64,
                MAX_STATE_BITS as u64,
            );
        }
        if self.max_refine_k > MAX_REFINE_K {
            return over(
                "max_refine_k",
                u64::from(self.max_refine_k),
                u64::from(MAX_REFINE_K),
            );
        }
        if self.max_refine_ands > MAX_REFINE_ANDS_CEILING {
            return over(
                "max_refine_ands",
                self.max_refine_ands as u64,
                MAX_REFINE_ANDS_CEILING as u64,
            );
        }
        if self.max_obs_ports > MAX_OBS_PORTS {
            return over(
                "max_obs_ports",
                self.max_obs_ports as u64,
                MAX_OBS_PORTS as u64,
            );
        }
        if self.max_cases > MAX_CASES {
            return over("max_cases", self.max_cases as u64, MAX_CASES as u64);
        }
        if self.max_refine_ports > MAX_REFINE_PORTS {
            return over(
                "max_refine_ports",
                self.max_refine_ports as u64,
                MAX_REFINE_PORTS as u64,
            );
        }
        if self.max_refine_solves > MAX_REFINE_SOLVES {
            return over(
                "max_refine_solves",
                self.max_refine_solves as u64,
                MAX_REFINE_SOLVES as u64,
            );
        }
        Ok(())
    }

    /// The budget class a receipt header prints: `route` when both numbers are the route
    /// budget's, `reduced` otherwise (every other valid value is smaller).
    pub fn class(&self) -> &'static str {
        if self.max_conflicts == ROUTE_MAX_CONFLICTS && self.max_check_work == ROUTE_MAX_CHECK_WORK
        {
            "route"
        } else {
            "reduced"
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Limits::ROUTE
    }
}
