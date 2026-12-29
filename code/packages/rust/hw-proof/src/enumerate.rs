//! # Exhaustive enumeration, 64 patterns at a time (VER18 sections 2.2, 5.1, 7.4)
//!
//! For a block small enough (`n <= enum_bits` AIG input bits, **inputs and state bits both
//! counted**) every one of the `2^n` assignments is evaluated, 64 per word, and compared with
//! the specification. Pattern `p` is the assignment whose bit `k` is bit `k` of `p`; AIG input
//! order is the primary inputs `i` then the state `s`.
//!
//! ```text
//!   word w covers patterns 64w .. 64w+63
//!   input word k, k < 6 :  a fixed alternating mask      (bit k of the lane number)
//!                  k >= 6:  all-ones or all-zeros         (bit k of 64w)
//!   lane l is valid iff 64w + l < 2^n   (only matters for n < 6)
//! ```
//!
//! ## `domain: full` (VER18 2.2)
//!
//! The result is `full` if and only if all of these hold, and `restricted:<ids>` otherwise:
//!
//! 1. every AIG input bit was enumerated, so `patterns = 2^n` exactly (and `cases = patterns`, since nothing was removed);
//! 2. no constraint (environment or invariant) removed a pattern: the claim has none;
//! 3. the comparison was against a specification evaluator separate from the circuit
//!    (the [`Concrete`](crate::domain::Concrete) domain, whose adder is not the AIG builder's).
//!
//! A claim with a constraint is evaluated only on the lanes where the constraint holds (and
//! is `restricted`), and `cases` is the **live** count: the patterns on which the constraints
//! hold (`patterns` still reports the `2^n` visited). Dropping one
//! pattern or adding one constraint changes the string; a test asserts both.
//!
//! ## The native cross-check (VER18 7.5)
//!
//! If the claim carries a native-integer form of the specification, each valid lane where the
//! constraints hold is also evaluated natively and compared with the concrete form. A
//! disagreement means the *specification* has two spellings that differ: `HW08`, neither
//! trusted.
//!
//! The two forms are both specification: this comparison never reads the netlist. So a caller
//! that enumerates many netlists against one claim (the mutation sweep) has nothing to learn
//! from repeating it, and uses [`enumerate_netlist`]: netlist against the concrete form only.
//! [`enumerate`], which [`crate::prove`] uses, always runs it.
//!
//! ## Cost
//!
//! `ceil(2^n / 64)` words, each one `step64` (one pass over the AIG) plus one concrete
//! specification evaluation: at the ceiling `n = 30` that is 2^24 words.

use crate::claim::{Claim, Kind, NativeIo};
use crate::domain::Lanes;
use crate::error::{echo, Code, Failure};
use crate::eval::{lanes_eval, port_map};
use crate::limits::{MAX_ENUM_BITS, MAX_ENUM_WORK};
use hnl_aig::CutAig;

/// The result of an enumeration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumResult {
    /// Live cases: the patterns on which the constraints hold, which is what a receipt's
    /// `cases` field reports (equal to `patterns` when the claim has no constraint).
    pub cases: u64,
    /// Patterns visited: `2^n`.
    pub patterns: u64,
    /// Patterns (satisfying the constraints) on which impl and spec disagree.
    pub failing: u64,
    /// The first failing pattern, if any.
    pub first_failing: Option<u64>,
    /// For a probed pattern: did enumeration find it failing? (`None` if no probe.)
    pub probe_failing: Option<bool>,
}

/// The alternating masks: bit `l` of `LANE_BIT[k]` is bit `k` of the lane number `l`.
const LANE_BIT: [u64; 6] = [
    0xAAAA_AAAA_AAAA_AAAA,
    0xCCCC_CCCC_CCCC_CCCC,
    0xF0F0_F0F0_F0F0_F0F0,
    0xFF00_FF00_FF00_FF00,
    0xFFFF_0000_FFFF_0000,
    0xFFFF_FFFF_0000_0000,
];

/// Input word `k` for the 64 patterns starting at `base` (a multiple of 64).
fn word(k: usize, base: u64) -> u64 {
    if k < 6 {
        LANE_BIT[k]
    } else if (base >> k) & 1 == 1 {
        !0
    } else {
        0
    }
}

/// The value of lane `l` of a bit-sliced value.
fn lane_value(v: &Lanes, l: u32) -> u64 {
    v.iter()
        .enumerate()
        .fold(0u64, |acc, (j, &w)| acc | (((w >> l) & 1) << j))
}

/// The work one enumeration of `cut` would do, saturating; compared with
/// [`crate::limits::MAX_ENUM_WORK`] before any enumeration starts.
///
/// ```text
///   per word   = AND nodes + port bits + 1                    (lanes_eval: one AIG pass)
///              + 64 * (port bits + input bits + 8)  if native (native_cross_check: every
///                                                              live lane, one call each)
///   work       = words * per word,   words = ceil(2^n / 64)
/// ```
///
/// `native` is whether the claim has a native form that this enumeration cross-checks.
pub fn enum_work(cut: &CutAig, native: bool) -> u64 {
    let n = cut.i.len() + cut.s.len();
    let words = if n >= 64 {
        u64::MAX
    } else {
        (1u64 << n).div_ceil(64)
    };
    let port_bits: usize = cut
        .input_ports
        .iter()
        .chain(&cut.output_ports)
        .map(|p| p.bits.width())
        .sum();
    let mut per_word = (cut.aig.num_ands() as u64)
        .saturating_add(port_bits as u64)
        .saturating_add(1);
    if native {
        let per_lane = (port_bits as u64)
            .saturating_add(n as u64)
            .saturating_add(8);
        per_word = per_word.saturating_add(per_lane.saturating_mul(64));
    }
    words.saturating_mul(per_word)
}

/// Enumerate every pattern of `claim` against `cut`. `flip` negates one spec group (a
/// spec-side control); `probe` asks whether that pattern was found failing.
///
/// Refuses (`HW01`) when the AIG input bits exceed `enum_bits` or the work exceeds
/// [`MAX_ENUM_WORK`]; the caller decides whether to enumerate at all, this is the second line of
/// defence.
pub fn enumerate(
    claim: &Claim<'_>,
    cut: &CutAig,
    enum_bits: u32,
    flip: Option<usize>,
    probe: Option<u64>,
) -> Result<EnumResult, Failure> {
    let native = flip.is_none() && claim.native.is_some();
    walk(claim, cut, enum_bits, flip, probe, native)
}

/// Enumerate every pattern of `claim` against `cut`, comparing the netlist with the concrete
/// specification **only**: no native cross-check, whatever the claim carries (see the module
/// documentation). The limits are those of [`enumerate`], with the work priced by
/// `enum_work(cut, false)`.
///
/// This is not a substitute for [`enumerate`] on the design a receipt is about: something must
/// still compare the two forms of the specification once. It is for the netlists that nobody
/// cites, such as the mutants of a sweep.
pub fn enumerate_netlist(
    claim: &Claim<'_>,
    cut: &CutAig,
    enum_bits: u32,
) -> Result<EnumResult, Failure> {
    walk(claim, cut, enum_bits, None, None, false)
}

/// The walk behind [`enumerate`] and [`enumerate_netlist`]: `native` says whether the native
/// form is compared too (only ever true for a claim that has one, unflipped).
fn walk(
    claim: &Claim<'_>,
    cut: &CutAig,
    enum_bits: u32,
    flip: Option<usize>,
    probe: Option<u64>,
    native: bool,
) -> Result<EnumResult, Failure> {
    let (n_i, n_s) = (cut.i.len(), cut.s.len());
    let n = n_i + n_s;
    if enum_bits > MAX_ENUM_BITS || n > enum_bits as usize {
        return Err(Failure::finding(
            Code::Hw01,
            format!("{n} AIG input bits are more than the enumeration limit {enum_bits}"),
        ));
    }
    let work = enum_work(cut, native);
    if work > MAX_ENUM_WORK {
        return Err(Failure::finding(
            Code::Hw01,
            format!("enumerating {n} AIG input bits is {work} units of work, more than the enumeration work limit {MAX_ENUM_WORK}"),
        ));
    }
    let total: u64 = 1u64 << n;
    let words = total.div_ceil(64);
    let map = port_map(cut)?;
    let mut failing = 0u64;
    let mut live_cases = 0u64;
    let mut first_failing = None;
    let mut probe_failing = probe.map(|_| false);

    for w in 0..words {
        let base = w * 64;
        let valid: u64 = if total - base >= 64 {
            !0
        } else {
            (1u64 << (total - base)) - 1
        };
        let all: Vec<u64> = (0..n).map(|k| word(k, base)).collect();
        let (iw, sw) = all.split_at(n_i);
        let e = lanes_eval(claim, cut, iw, sw, flip)?;
        let bad_any = e.bad.iter().fold(0u64, |a, &b| a | b);
        let live = valid & e.ok;
        let fails = bad_any & live;
        live_cases += u64::from(live.count_ones());
        failing += u64::from(fails.count_ones());
        if first_failing.is_none() && fails != 0 {
            first_failing = Some(base + u64::from(fails.trailing_zeros()));
        }
        if let Some(p) = probe {
            if p / 64 == w {
                probe_failing = Some((fails >> (p % 64)) & 1 == 1);
            }
        }
        if native {
            native_cross_check(claim, cut, &map, iw, sw, &e.spec, live, base)?;
        }
    }
    Ok(EnumResult {
        cases: live_cases,
        patterns: total,
        failing,
        first_failing,
        probe_failing,
    })
}

/// Compare the native form with the concrete form on every live lane (VER18 7.5).
#[allow(clippy::too_many_arguments)]
fn native_cross_check(
    claim: &Claim<'_>,
    cut: &CutAig,
    map: &[Vec<Option<usize>>],
    iw: &[u64],
    sw: &[u64],
    spec: &[Lanes],
    live: u64,
    base: u64,
) -> Result<(), Failure> {
    let native = claim.native.as_ref().expect("checked by the caller");
    // At most 30 AIG input bits are enumerated, so inputs, ports' data bits and the state fit a
    // u64; an output port can still be wider.
    for p in &cut.output_ports {
        if p.bits.width() > 64 {
            return Err(Failure::finding(
                Code::Hw10,
                format!(
                    "the native form needs output ports of at most 64 bits, {} has {}",
                    echo(&p.name),
                    p.bits.width()
                ),
            ));
        }
    }
    for l in (0..64u32).filter(|&l| (live >> l) & 1 == 1) {
        let inputs: Vec<u64> = map
            .iter()
            .map(|row| {
                row.iter().enumerate().fold(0u64, |acc, (b, k)| {
                    acc | (k.map_or(0, |k| (iw[k] >> l) & 1) << b)
                })
            })
            .collect();
        let state = sw
            .iter()
            .enumerate()
            .fold(0u64, |acc, (b, &w)| acc | (((w >> l) & 1) << b));
        let out = native(&NativeIo { inputs, state });
        let mask = |w: usize| {
            u32::try_from(w)
                .ok()
                .and_then(|w| 1u64.checked_shl(w))
                .map_or(!0u64, |v| v - 1)
        };
        let mismatch = |what: &str, got: u64, want: u64| {
            Failure::finding(
                Code::Hw08,
                format!(
                    "the native and concrete forms of the specification disagree on {} at pattern {}: native {got:#x}, concrete {want:#x}",
                    echo(what),
                    base + u64::from(l)
                ),
            )
        };
        if out.outputs.len() != cut.output_ports.len() {
            return Err(Failure::finding(
                Code::Hw10,
                format!(
                    "the native form returns {} outputs, the netlist has {} output ports",
                    out.outputs.len(),
                    cut.output_ports.len()
                ),
            ));
        }
        for (g, port) in cut.output_ports.iter().enumerate() {
            let w = port.bits.width();
            let (got, want) = (out.outputs[g] & mask(w), lane_value(&spec[g], l));
            if got != want {
                return Err(mismatch(&port.name, got, want));
            }
        }
        if claim.kind == Kind::Step {
            let w = cut.s.len();
            let (got, want) = (
                out.next & mask(w),
                lane_value(&spec[cut.output_ports.len()], l),
            );
            if got != want {
                return Err(mismatch("next-state", got, want));
            }
        }
    }
    Ok(())
}
