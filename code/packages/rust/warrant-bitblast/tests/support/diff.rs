//! The differential of VER04w 13.1: the ground evaluator against `Aig::simulate` of
//! the lowered model, case by case.
//!
//! ```text
//!   source text ──► parse ──► check ──┬──► EvalSide        (u32 arithmetic, bits.rs)
//!                                     │          │
//!                                     │      expected[]  ◄── third witness: a u128 closure
//!                                     │          │            written from VER04w 5.1
//!                                     └──► lower ──► Aig ──► simulate (64 cases per call)
//!                                                              │
//!                                              compared, case by case, with expected[]
//! ```
//!
//! ## Regimes (13.1), and the words used for them
//!
//! ```text
//!   total input bits <= 16     exhaustive : all 2^k cases; the run asserts the count is 2^k
//!   total input bits  > 16     sampled    : corners (capped at 4096) + 4096 seeded random
//! ```
//!
//! The corners are the cross product of `{0, 1, 2^(N-1)-1, 2^(N-1), 2^N-2, 2^N-1}`
//! per input.  Nothing here is called "proved": a run is `exhaustive` or `sampled`.
//!
//! ## The vacuity guard (13.3 item 5)
//!
//! The set of output bits that are constant is **derived from the reference** (the
//! `u128` closure, or the evaluator when a model has none), by evaluating it over the
//! same inputs.  A bit that is constant in the circuit but not in the reference, or
//! the other way round, is a failure.  A model whose catalogue entry says which bits
//! must be constant (`zext`'s high bits, `shl` with `n >= N`, `bit` with `i >= N`)
//! must have exactly those.

use std::sync::Mutex;

use bit_blaster::aig::{edge_value, Aig, Edge};
use bit_blaster::bv::BitVec;
use warrant_bitblast::{lower_flat, AigBackend, BlastError, LowerLimits};

use super::backends::{Mutant, Sabotaged, SabotagedPrimitives, Wrapped, WiringOnly};
use super::doc::{signature, with_checked, EvalSide};
use super::rng::Rng;

/// The largest total input width that is run exhaustively.
pub const EXHAUSTIVE_BITS: u32 = 16;

/// The word for a run.  Never "proved" (VER04w 17).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Regime {
    Exhaustive,
    Sampled,
}

impl Regime {
    pub fn label(self) -> &'static str {
        match self {
            Regime::Exhaustive => "exhaustive",
            Regime::Sampled => "sampled",
        }
    }
}

/// A `u128` reference closure: parameter values in, result out.
pub type Reference = Box<dyn Fn(&[u128]) -> u128>;

/// One model of the catalogue.
pub struct Entry {
    pub id: String,
    pub family: &'static str,
    pub src: String,
    pub model: String,
    pub reference: Option<Reference>,
    /// The output bits that must be constant, when the specification says which.
    pub expect_const: Option<u32>,
}

/// Everything about an entry that does not depend on the circuit: the cases and what
/// the evaluator (and the reference) said about each.
pub struct Prepared {
    pub id: String,
    pub family: &'static str,
    pub src: String,
    pub model: String,
    pub param_widths: Vec<u32>,
    pub out_width: u32,
    pub input_bits: u32,
    pub regime: Regime,
    pub seed: u64,
    /// `n_cases * param_widths.len()` values, case-major.
    pub assignments: Vec<u32>,
    pub expected: Vec<u32>,
    /// Cases where the evaluator and the `u128` reference disagree.
    pub reference_mismatches: usize,
    pub reference_const_mask: u32,
    pub expect_const: Option<u32>,
}

impl Prepared {
    pub fn n_cases(&self) -> usize {
        self.expected.len()
    }

    fn out_mask(&self) -> u32 {
        mask32(self.out_width)
    }
}

pub fn mask32(width: u32) -> u32 {
    if width >= 32 {
        u32::MAX
    } else {
        (1u32 << width) - 1
    }
}

/// FNV-1a of a string: gives each model its own random stream from one run seed.
fn fnv(s: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The corner values of a `w`-bit input.
fn corners(w: u32) -> Vec<u32> {
    let top = 1u64 << w;
    let mut v: Vec<u64> = vec![0, 1, (top >> 1).saturating_sub(1), top >> 1, top - 2, top - 1]
        .into_iter()
        .filter(|x| *x < top)
        .collect();
    v.sort_unstable();
    v.dedup();
    v.into_iter().map(|x| x as u32).collect()
}

/// Every assignment for parameters of `widths`, and the regime it is.
fn assignments(widths: &[u32], exhaustive_bits: u32, seed: u64) -> (Vec<u32>, Regime) {
    let k: u32 = widths.iter().sum();
    let mut out = Vec::new();
    if k <= exhaustive_bits {
        for c in 0u64..(1u64 << k) {
            let mut shift = 0;
            for &w in widths {
                out.push(((c >> shift) & ((1u64 << w) - 1)) as u32);
                shift += w;
            }
        }
        return (out, Regime::Exhaustive);
    }
    // corners: the cross product, capped at 4096
    let per: Vec<Vec<u32>> = widths.iter().map(|&w| corners(w)).collect();
    let mut idx = vec![0usize; widths.len()];
    let mut count = 0;
    'cross: loop {
        for (j, &i) in idx.iter().enumerate() {
            out.push(per[j][i]);
        }
        count += 1;
        if count >= 4096 {
            break;
        }
        let mut j = 0;
        loop {
            if j == idx.len() {
                break 'cross;
            }
            idx[j] += 1;
            if idx[j] < per[j].len() {
                break;
            }
            idx[j] = 0;
            j += 1;
        }
    }
    let mut rng = Rng::new(seed);
    for _ in 0..4096 {
        for &w in widths {
            out.push((rng.next_u64() & ((1u64 << w) - 1)) as u32);
        }
    }
    (out, Regime::Sampled)
}

/// Evaluate an entry on every case.  `exhaustive_bits` is [`EXHAUSTIVE_BITS`] unless a
/// caller wants a cheaper sweep (the label then follows the cases actually run).
pub fn prepare(entry: &Entry, base_seed: u64, exhaustive_bits: u32) -> Prepared {
    let seed = base_seed ^ fnv(&entry.id);
    let (widths, out_width, expected, assigns, regime) =
        with_checked(&entry.src, |file, checked| {
            let (params, out_width) = signature(file, checked, &entry.model)
                .unwrap_or_else(|| panic!("{}: not a flat-able signature", entry.id));
            assert!(out_width <= 32, "{}: a result over 32 bits", entry.id);
            let widths: Vec<u32> = params.iter().map(|(_, w)| *w).collect();
            let (assigns, regime) = assignments(&widths, exhaustive_bits, seed);
            let mut side = EvalSide::new(file, checked, &entry.model);
            let n = widths.len();
            let expected: Vec<u32> = if n == 0 {
                vec![side.call(&[])]
            } else {
                assigns.chunks(n).map(|c| side.call(c)).collect()
            };
            (widths, out_width, expected, assigns, regime)
        });
    // zero-parameter models have one case and no assignment values
    let n = widths.len();
    let input_bits: u32 = widths.iter().sum();

    let mut reference_mismatches = 0;
    let mut and_all = u32::MAX;
    let mut or_all = 0u32;
    for (i, &e) in expected.iter().enumerate() {
        let r = match &entry.reference {
            Some(f) => {
                let args: Vec<u128> = (0..n).map(|j| u128::from(assigns[i * n + j])).collect();
                let r = f(&args);
                if r != u128::from(e) {
                    reference_mismatches += 1;
                }
                r as u32
            }
            None => e,
        };
        and_all &= r;
        or_all |= r;
    }
    let reference_const_mask = (and_all | !or_all) & mask32(out_width);
    Prepared {
        id: entry.id.clone(),
        family: entry.family,
        src: entry.src.clone(),
        model: entry.model.clone(),
        param_widths: widths,
        out_width,
        input_bits,
        regime,
        seed,
        assignments: assigns,
        expected,
        reference_mismatches,
        reference_const_mask,
        expect_const: entry.expect_const,
    }
}

/// What one backend's circuit did on a prepared entry.
pub struct Run {
    pub mismatches: usize,
    pub first: Option<String>,
    pub circuit_const_mask: u32,
}

/// Lower the model of `src` into `backend`, returning the graph, the input vectors and
/// the output.  The signature is read from `src`, which may be a mutated text.
pub fn build<B: Wrapped>(
    mut backend: B,
    src: &str,
    model: &str,
) -> Result<(Aig, Vec<BitVec>, BitVec), BlastError> {
    with_checked(src, |file, checked| {
        let (params, _) = signature(file, checked, model).expect("signature");
        let args: Vec<BitVec> = params
            .iter()
            .map(|(_, w)| BitVec::input(backend.aig_mut(), *w as usize))
            .collect();
        let out = lower_flat(&mut backend, file, checked, model, &args, LowerLimits::default())?;
        let out = join(out);
        Ok((backend.into_aig(), args, out))
    })
}

/// The result leaves as one vector, the first leaf lowest (VER04y 3.6).
fn join(leaves: Vec<BitVec>) -> BitVec {
    BitVec {
        bits: leaves.into_iter().flat_map(|l| l.bits).collect(),
    }
}

/// Simulate `aig` on every case of `p` and compare with the evaluator.  `src` is the
/// text the circuit was built from (the mutated text, for a source mutant).
pub fn compare(p: &Prepared, aig: &Aig, out: &BitVec) -> Run {
    let n = p.param_widths.len();
    let total = p.input_bits as usize;
    let cases = p.n_cases();
    let mut mismatches = 0;
    let mut first = None;
    let (mut and_all, mut or_all) = (u32::MAX, 0u32);
    let mut base = 0;
    while base < cases {
        let lanes = (cases - base).min(64);
        let mut words = vec![0u64; aig.num_inputs().max(total)];
        for l in 0..lanes {
            let mut off = 0;
            for j in 0..n {
                let v = p.assignments[(base + l) * n + j];
                for i in 0..p.param_widths[j] as usize {
                    words[off + i] |= u64::from((v >> i) & 1) << l;
                }
                off += p.param_widths[j] as usize;
            }
        }
        let nodes = aig.simulate(&words);
        for l in 0..lanes {
            let mut v = 0u32;
            for (i, &e) in out.bits.iter().enumerate() {
                v |= (((edge_value(&nodes, e) >> l) & 1) as u32) << i;
            }
            and_all &= v;
            or_all |= v;
            let want = p.expected[base + l];
            if v != want {
                mismatches += 1;
                if first.is_none() {
                    let args = &p.assignments[(base + l) * n..(base + l) * n + n];
                    first = Some(format!(
                        "{} (seed {:#x}): inputs {:?}: evaluator {}, circuit {}",
                        p.id, p.seed, args, want, v
                    ));
                }
            }
        }
        base += lanes;
    }
    Run {
        mismatches,
        first,
        circuit_const_mask: (and_all | !or_all) & p.out_mask(),
    }
}

/// Run `p` on `backend` (built from `p.src`).
pub fn run_on<B: Wrapped>(p: &Prepared, backend: B) -> Result<Run, BlastError> {
    let (aig, _args, out) = build(backend, &p.src, &p.model)?;
    Ok(compare(p, &aig, &out))
}

/// The two honest backends: the `bit-blaster` one with its overrides, and the one that
/// takes every default body.
pub fn primary() -> AigBackend {
    AigBackend::new(1 << 20)
}

pub fn wiring() -> WiringOnly {
    WiringOnly::new(1 << 20)
}

/// Check one entry end to end; the empty vector means it passed.
pub fn check(entry: &Entry, base_seed: u64, exhaustive_bits: u32) -> Vec<String> {
    let p = prepare(entry, base_seed, exhaustive_bits);
    check_prepared(&p)
}

pub fn check_prepared(p: &Prepared) -> Vec<String> {
    let mut failures = Vec::new();
    record(p);
    if p.regime == Regime::Exhaustive {
        let want = 1usize << p.input_bits;
        if p.n_cases() != want {
            failures.push(format!("{}: ran {} cases, 2^{} is {}", p.id, p.n_cases(), p.input_bits, want));
        }
    }
    if p.reference_mismatches != 0 {
        failures.push(format!(
            "{} (seed {:#x}): the evaluator and the u128 reference disagree on {} cases",
            p.id, p.seed, p.reference_mismatches
        ));
    }
    if let (Some(want), Regime::Exhaustive) = (p.expect_const, p.regime) {
        if p.reference_const_mask != want {
            failures.push(format!(
                "{}: constant output bits {:#b}, the specification says {:#b}",
                p.id, p.reference_const_mask, want
            ));
        }
    }
    for (name, run) in [
        ("bit-blaster", run_on(p, primary())),
        ("wiring-only", run_on(p, wiring())),
    ] {
        match run {
            Err(e) => failures.push(format!("{} ({name}): lowering refused: {e}", p.id)),
            Ok(r) => {
                if let Some(f) = r.first {
                    failures.push(format!("{name}: {f} ({} mismatches)", r.mismatches));
                }
                if r.circuit_const_mask != p.reference_const_mask {
                    failures.push(format!(
                        "{} ({name}): circuit constant bits {:#b}, reference {:#b}",
                        p.id, r.circuit_const_mask, p.reference_const_mask
                    ));
                }
            }
        }
    }
    failures
}

// ---------------------------------------------------------------- the mutants ----

/// Was `mutant` killed by this entry?  Killed means the mutant's circuit disagrees with
/// the evaluator on some case AND, built into one graph with the primary circuit, has
/// at least one output edge that differs (13.3 item 3).  A mutant that hash-conses into
/// the primary is "equivalent on this model", never "killed".
///
/// A mutant is tried on two shapes of the backend: [`Sabotaged`] over the `bit-blaster`
/// backend, whose overrides bypass the primitives (so `zext`, the shifts, `bit` and the
/// comparisons are reachable), and [`SabotagedPrimitives`], whose derived methods are the
/// trait defaults and so go THROUGH the mutated `slice`, `concat` and the rest (the
/// shape a `BvDomain` adapter has).  Killed on either counts.
pub fn killed_by(p: &Prepared, mutant: Mutant) -> bool {
    killed_on(
        p,
        mutant,
        |m| Sabotaged::new(primary(), Some(m)),
        |a| Sabotaged::new(AigBackend::with_aig(a, 1 << 20), None),
    ) || killed_on(
        p,
        mutant,
        |m| SabotagedPrimitives::new(primary(), Some(m)),
        |a| SabotagedPrimitives::new(AigBackend::with_aig(a, 1 << 20), None),
    )
}

fn killed_on<B: Wrapped>(
    p: &Prepared,
    mutant: Mutant,
    make_mutant: impl FnOnce(Mutant) -> B,
    make_primary: impl FnOnce(Aig) -> B,
) -> bool {
    let Ok((aig, args, out_m)) = build(make_mutant(mutant), &p.src, &p.model) else {
        return false;
    };
    let run = compare(p, &aig, &out_m);
    if run.mismatches == 0 {
        return false;
    }
    let primary_out = with_checked(&p.src, |file, checked| {
        let mut b = make_primary(aig);
        lower_flat(&mut b, file, checked, &p.model, &args, LowerLimits::default()).map(join)
    });
    match primary_out {
        Ok(out_p) => out_p.bits != out_m.bits,
        Err(_) => false,
    }
}

/// The edges of a vector, for readable assertions.
pub fn edges(v: &BitVec) -> Vec<Edge> {
    v.bits.clone()
}

// ------------------------------------------------------------------- the tally ----

/// The totals printed at the end of a run, so the labels are visible in the log.
#[derive(Default, Debug, Clone)]
pub struct Tally {
    pub exhaustive_models: u64,
    pub exhaustive_cases: u64,
    pub sampled_models: u64,
    pub sampled_cases: u64,
}

pub static TALLY: Mutex<Tally> = Mutex::new(Tally {
    exhaustive_models: 0,
    exhaustive_cases: 0,
    sampled_models: 0,
    sampled_cases: 0,
});

fn record(p: &Prepared) {
    let mut t = TALLY.lock().unwrap_or_else(|e| e.into_inner());
    match p.regime {
        Regime::Exhaustive => {
            t.exhaustive_models += 1;
            t.exhaustive_cases += p.n_cases() as u64;
        }
        Regime::Sampled => {
            t.sampled_models += 1;
            t.sampled_cases += p.n_cases() as u64;
        }
    }
}

pub fn tally() -> Tally {
    TALLY.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
