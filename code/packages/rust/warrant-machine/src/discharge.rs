//! # `discharge`: one `refines` claim, to rows or to one diagnostic (VER04y 7)
//!
//! ```text
//!   document --> prepare (defaults, conjuncts, sizes)
//!            --> WarrantSystem (blasted step/out/init, sabotaged copies, evaluator replay)
//!            --> SpecMachine + Conjunct predicates + wire map
//!            --> hw_proof::prove_system
//!                     ok:  inv/base inv/step init refine   rung checked
//!                     no:  W0812 W0813 W0818 W0819 W0820 W0821
//! ```

use crate::confirm::confirm;
use crate::diag::{Diagnostic, DISAGREES, SPURIOUS_NOTE, UNREACHABLE_CLOCK, UNREACHABLE_CONJUNCT};
use crate::domain::lower_in;
use crate::limits::DischargeLimits;
use crate::load::with_document_limits;
use crate::pred::Conjunct;
use crate::prepare::{layout_digest, shared_models, with_prepared, Prepared};
use crate::spec::SpecMachine;
use crate::system::{blast_diagnostic, WarrantSystem};
use crate::witness::Judge;
use bit_blaster::aig::Edge;
use bit_blaster::bv::BitVec;
use coding_adventures_sha256::sha256_hex;
use coding_adventures_warrant_grammar::checker::{CheckedWarrantModule, FlatLeaf};
use coding_adventures_warrant_grammar::parser::WarrantFile;
use hw_proof::{
    prove_system, rungs, AbsMap, Claim, Code, Counterexample, Failure, Refinement, Replay, Row,
    Rung, SystemDescription, SystemIdentity,
};
use warrant_bitblast::{lower_flat, AigBackend};

/// The assumption ids a `checked` result of this path rests on (VER04y 7.6).
pub const ASSUMPTIONS: [&str; 6] = [
    "tcb.drat.checker-correct",
    "tcb.bitblast.encoding-correct",
    "tcb.hw-proof.control-faithful",
    "tcb.warrant.lowering-agrees",
    "gate.isa-model.warrant-matches-rust",
    "gate.isa-model.matches-oracles",
];

/// What a discharged claim says.
#[derive(Clone, Debug)]
pub struct ClaimReport {
    /// The evidence rows: `inv/base`, `inv/step` (when there is an invariant), `init`,
    /// `refine`.
    pub rows: Vec<Row>,
    /// For each row, the id of the sabotaged candidate that fired as its control. The ids
    /// are stable; the row's `control-index` is a position in the list of its own form.
    pub controls: Vec<String>,
    /// The weakest rung of the rows.
    pub rung: Rung,
    /// The exact label of the `refine` row (VER04y 7.5).
    pub label: String,
    /// The assumption ids of VER04y 7.6.
    pub assumptions: Vec<String>,
}

/// Wraps the evaluator that replays SAT models. The command line wraps nothing; a test wraps
/// a second engine that disagrees, to see that the disagreement is refused. A wrapper can only
/// ever make a discharge fail: the evaluator is asked about SAT models and vacuity
/// witnesses, never about an UNSAT answer.
pub type WitnessHook = dyn for<'x> Fn(&'x dyn Replay) -> Box<dyn Replay + 'x>;

/// Sees, and may alter, the DRAT text of the `refine` obligation's main solve before the
/// checkers read it. The other solves of a discharge (the invariant rows, `init`, the
/// controls and the vacuity witnesses) do not pass through it. The command line passes none; a
/// test flips a literal, to see the certificate refused. The checkers hold the altered text
/// against the same formula, so this too can only ever make a discharge fail.
///
/// The hook may borrow for `'h`, so a test can count into a local without shared ownership.
pub type CertificateHook<'h> = dyn Fn(&mut String) + 'h;

/// What a test may put between the parts of a discharge.
#[derive(Clone, Copy, Default)]
struct Hooks<'h> {
    witness: Option<&'h WitnessHook>,
    certificate: Option<&'h CertificateHook<'h>>,
}

/// Parse, check and discharge one claim of the document `bytes`.
///
/// This is the only way in: the rows name the document by a SHA-256 that is computed here,
/// from the same bytes that are parsed, so no caller can name one document and check another.
///
/// (VER04y 7.1 sketched a `discharge(file, checked, claim, limits)`; a parsed file does not
/// carry its bytes.)
pub fn discharge_document(
    bytes: &[u8],
    claim: &str,
    limits: &DischargeLimits,
) -> Result<ClaimReport, Diagnostic> {
    discharge_document_with(bytes, claim, limits, None)
}

/// [`discharge_document`] with the evaluator wrapped by `hook`.
pub fn discharge_document_with(
    bytes: &[u8],
    claim: &str,
    limits: &DischargeLimits,
    hook: Option<&WitnessHook>,
) -> Result<ClaimReport, Diagnostic> {
    let hooks = Hooks {
        witness: hook,
        certificate: None,
    };
    discharge_hooked(bytes, claim, limits, hooks)
}

/// [`discharge_document`] with `hook` given the `refine` obligation's certificate on its way
/// to the checkers ([`CertificateHook`]).
pub fn discharge_document_handing(
    bytes: &[u8],
    claim: &str,
    limits: &DischargeLimits,
    hook: &CertificateHook<'_>,
) -> Result<ClaimReport, Diagnostic> {
    let hooks = Hooks {
        witness: None,
        certificate: Some(hook),
    };
    discharge_hooked(bytes, claim, limits, hooks)
}

fn discharge_hooked(
    bytes: &[u8],
    claim: &str,
    limits: &DischargeLimits,
    hooks: Hooks<'_>,
) -> Result<ClaimReport, Diagnostic> {
    let sha = sha256_hex(bytes);
    with_document_limits(bytes, limits.machine, |file, checked| {
        discharge_checked(file, checked, claim, &sha, limits, hooks)
    })?
}

/// Every claim of the document `bytes`, in claim-name order, and the digest their rows name
/// (for the receipt's header).
pub(crate) fn discharge_every_claim(
    bytes: &[u8],
    limits: &DischargeLimits,
) -> Result<(String, Vec<(String, ClaimReport)>), Diagnostic> {
    let sha = sha256_hex(bytes);
    let claims = with_document_limits(bytes, limits.machine, |file, checked| {
        checked
            .refinements
            .keys()
            .map(|name| {
                discharge_checked(file, checked, name, &sha, limits, Hooks::default())
                    .map(|r| (name.clone(), r))
            })
            .collect::<Result<Vec<_>, _>>()
    })??;
    Ok((sha, claims))
}

/// One claim of an already checked document. `document_sha` must be the digest of the bytes
/// `file` was parsed from, which is why only the two functions above call it.
fn discharge_checked(
    file: &WarrantFile<'_>,
    checked: &CheckedWarrantModule,
    claim: &str,
    document_sha: &str,
    limits: &DischargeLimits,
    hooks: Hooks<'_>,
) -> Result<ClaimReport, Diagnostic> {
    with_prepared(file, checked, claim, limits, |p| {
        run(p, document_sha, limits, hooks)
    })
}

/// Lower every model of the claim once, so that a model outside the fragment or over a
/// budget is W0812 or W0813 under its own name, and not a failure inside the driver.
fn dry_run(p: &Prepared<'_, '_>, limits: &DischargeLimits) -> Result<(), Diagnostic> {
    let mut names: Vec<(&str, Vec<u32>)> = Vec::new();
    let widths = |layout: &[FlatLeaf]| layout.iter().map(|l| l.width).collect::<Vec<_>>();
    let istate = widths(&p.impl_m.state_layout);
    let iin = widths(&p.impl_m.input_layout);
    let astate = widths(&p.spec_m.state_layout);
    let ain = widths(&p.spec_m.input_layout);
    let cat = |head: &[u32], n: usize| {
        let mut v = head.to_vec();
        (0..n).for_each(|_| v.extend(&iin));
        v
    };
    names.push((&p.claim.abs, istate.clone()));
    names.push((&p.spec_m.step, [&astate[..], &ain].concat()));
    names.push((&p.spec_m.init, astate.clone()));
    if let Some(m) = &p.spec_m.inv {
        names.push((m, astate.clone()));
    }
    for m in p.inv.iter().chain(p.boundary.iter().map(|(_, m)| m)) {
        names.push((m, istate.clone()));
    }
    for (&k, m) in &p.claim.done {
        names.push((m, cat(&astate, k as usize)));
    }
    for (&k, m) in &p.claim.ext {
        names.push((m, cat(&[], k as usize)));
    }
    for (&k, m) in &p.claim.obs {
        names.push((m, cat(&astate, k.saturating_sub(1) as usize)));
    }
    let lowering = limits.blast.lowering();
    for (model, args) in names {
        let mut d = hw_proof::Symbolic::new(
            Default::default(),
            usize::try_from(limits.blast.max_ands).unwrap_or(usize::MAX),
        );
        let args: Vec<_> = args
            .iter()
            .map(|&w| hw_proof::BvDomain::constant(&mut d, w as usize, 0))
            .collect();
        lower_in(&mut d, p.file, p.checked, model, &args, lowering).map_err(blast_diagnostic)?;
    }
    Ok(())
}

/// `model` lowered over one fresh variable for each leaf of `layout`: the variables' edges
/// in layout order, and the result's edges.
fn blast_over(
    p: &Prepared<'_, '_>,
    limits: &DischargeLimits,
    layout: &[FlatLeaf],
    model: &str,
) -> Result<(Vec<Edge>, Vec<Edge>), Diagnostic> {
    let mut b = AigBackend::new(limits.blast.max_ands);
    let vars: Vec<_> = layout.iter().map(|l| b.input(l.width)).collect();
    let lowering = limits.blast.lowering();
    let out =
        lower_flat(&mut b, p.file, p.checked, model, &vars, lowering).map_err(blast_diagnostic)?;
    let flat = |v: &[BitVec]| v.iter().flat_map(|x| x.bits.iter().copied()).collect();
    Ok((flat(&vars), flat(&out)))
}

/// The driver is handed the checker's wire map, and the miters are built from it, not from
/// the `abs` model. So lower `abs` here and require each bit of its result to be exactly the
/// state bit the map names (VER04y 5.3: `abs` is wiring).
fn check_wiring(p: &Prepared<'_, '_>, limits: &DischargeLimits) -> Result<(), Diagnostic> {
    let layout = &p.impl_m.state_layout;
    let (state, image) = blast_over(p, limits, layout, &p.claim.abs)?;
    let wired: Vec<Option<Edge>> = p
        .claim
        .abs_map
        .iter()
        .map(|&b| state.get(b as usize).copied())
        .collect();
    if wired == image.into_iter().map(Some).collect::<Vec<_>>() {
        Ok(())
    } else {
        Err(Diagnostic::new(
            "W0821",
            format!(
                "{DISAGREES}: the checker's wire map is not what `{}` lowers to",
                p.claim.abs
            ),
        ))
    }
}

/// Whether the 1-bit `model` over `layout` lowers to the constant true.
fn always_true(
    p: &Prepared<'_, '_>,
    limits: &DischargeLimits,
    layout: &[FlatLeaf],
    model: &str,
) -> Result<bool, Diagnostic> {
    let (_, out) = blast_over(p, limits, layout, model)?;
    // `TRUE` is the negation of the constant false edge.
    Ok(out == [!Edge::FALSE])
}

/// Refuse premises and conclusions that say nothing (VER04y 7.4), before the driver runs.
///
/// * A `boundary` or `inv` conjunct that is the constant true: no state can violate it, so
///   its flipped control would "pass" without showing anything. Only what the lowering folds
///   is seen here; a tautology it does not fold is a weaker premise, not an unsound one.
/// * An `init` row with nothing to conclude: no boundary, the specification's `init` true
///   everywhere, and no `A.inv` that could be false.
fn check_vacuity(p: &Prepared<'_, '_>, limits: &DischargeLimits) -> Result<(), Diagnostic> {
    let vacuous = |what: String| Diagnostic::new("W0820", format!("vacuous claim: {what}"));
    let boundary = p
        .boundary
        .iter()
        .map(|(n, m)| (format!("boundary {n}"), *m));
    let inv = p.inv.iter().enumerate();
    let inv = inv.map(|(j, m)| (format!("inv conjunct {j}"), *m));
    for (name, model) in boundary.chain(inv) {
        if always_true(p, limits, &p.impl_m.state_layout, model)? {
            return Err(vacuous(format!(
                "{name} is true in every state: it constrains nothing"
            )));
        }
    }
    let spec = &p.spec_m.state_layout;
    let inv_says = match &p.spec_m.inv {
        Some(m) => !always_true(p, limits, spec, m)?,
        None => false,
    };
    if p.boundary.is_empty() && !inv_says && always_true(p, limits, spec, &p.spec_m.init)? {
        return Err(vacuous(
            "the `init` row has nothing to check: the specification's `init` is true in every state, it has no `inv` that could fail, and the claim has no boundary"
                .to_string(),
        ));
    }
    Ok(())
}

fn run(
    p: &Prepared<'_, '_>,
    document_sha: &str,
    limits: &DischargeLimits,
    hooks: Hooks<'_>,
) -> Result<ClaimReport, Diagnostic> {
    let engine = |what: String| Diagnostic::new("W0821", format!("the engine cannot run: {what}"));
    let judge = Judge::new(p);
    let wrapped = hooks.witness.map(|h| h(&judge));
    let witness: &dyn Replay = match &wrapped {
        Some(w) => w.as_ref(),
        None => &judge,
    };
    let system_name = format!("warrant:{document_sha}");
    let identity = SystemIdentity {
        netlist: system_name.clone(),
        module: p.file.name.to_string(),
        module_sha: system_name,
    };
    let description = SystemDescription {
        impl_machine: p.impl_m.name.clone(),
        spec_machine: p.spec_m.name.clone(),
        layout: layout_digest([p.impl_m, p.spec_m]),
        shared: shared_models(p.file, &p.impl_m.step, &p.spec_m.step),
    };
    let system = WarrantSystem::new(p, limits.blast, identity, description, witness)?
        .handing(hooks.certificate);
    dry_run(p, limits)?;
    check_wiring(p, limits)?;
    check_vacuity(p, limits)?;

    // The wire map: each spec field takes the impl state bits that `abs` wires to it.
    let mut abs = AbsMap::new();
    for (j, leaf) in p.spec_m.state_layout.iter().enumerate() {
        let (lo, w) = (leaf.offset as usize, leaf.width as usize);
        let bits: Vec<usize> = p
            .claim
            .abs_map
            .get(lo..lo + w)
            .ok_or_else(|| engine("the wire map is short".to_string()))?
            .iter()
            .map(|&b| b as usize)
            .collect();
        abs = abs.field(&crate::spec::leaf_id("f", j, leaf), &bits);
    }
    for path in &p.claim.control {
        let leaf = p
            .impl_m
            .state_layout
            .iter()
            .find(|l| &l.path == path)
            .ok_or_else(|| engine(format!("control names no state leaf `{path}`")))?;
        let lo = leaf.offset as usize;
        abs = abs.control(&(lo..lo + leaf.width as usize).collect::<Vec<_>>());
    }

    let lowering = limits.blast.lowering();
    let spec = SpecMachine { p, lowering };
    let conjunct = |model| Conjunct::new(p, model, lowering);
    let boundary: Vec<(&str, Conjunct<'_, '_, '_>)> = p
        .boundary
        .iter()
        .map(|(name, m)| (name.as_str(), conjunct(*m)))
        .collect();
    let inv: Vec<Conjunct<'_, '_, '_>> = p.inv.iter().map(|m| conjunct(m)).collect();
    let source = format!("warrant:{document_sha}/{}", p.claim.name);
    let mut r = Refinement::new(&spec, &source, p.claim.steps).abs(abs);
    for (name, pred) in &boundary {
        r = r.boundary(name, pred);
    }
    for pred in &inv {
        r = r.inv(pred);
    }
    // Every output is observed (VER04y 6.1 (d)).
    for (j, leaf) in p.impl_m.out_layout.iter().enumerate() {
        r = r.observe(&crate::spec::leaf_id("o", j, leaf));
    }
    let claim = Claim::refine_of_system(&p.claim.name, &r);
    let report = prove_system(&claim, &system, &limits.hw);
    // `Pred::eval` cannot return an error, so ask each conjunct whether it could be built.
    if let Some(c) = boundary
        .iter()
        .map(|(_, c)| c)
        .chain(&inv)
        .find(|c| c.failed())
    {
        return Err(engine(format!(
            "the conjunct `{}` did not lower inside the driver",
            c.model()
        )));
    }
    let report = report.map_err(|f| diagnose(&judge, p, f))?;
    let rows = report.rows;
    let controls = rows
        .iter()
        .map(|r| system.control_id(r.kind, r.control_index))
        .collect();
    let rung = rungs(&rows).into_iter().min().unwrap_or(Rung::Tested);
    let label = rows.last().map(|r| r.label.clone()).unwrap_or_default();
    Ok(ClaimReport {
        rows,
        controls,
        rung,
        label,
        assumptions: ASSUMPTIONS.iter().map(|s| s.to_string()).collect(),
    })
}

/// `path=value` for each leaf of `layout` in the flat `bits`.
fn leaves(layout: &[FlatLeaf], bits: &[bool]) -> String {
    layout
        .iter()
        .map(|l| {
            let lo = l.offset as usize;
            let v = bits
                .get(lo..lo + l.width as usize)
                .unwrap_or(&[])
                .iter()
                .rev()
                .fold(0u32, |a, &b| (a << 1) | u32::from(b));
            let path = if l.path.is_empty() { "value" } else { &l.path };
            format!("{path}={v}")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A confirmed counterexample is W0818; one the evaluator does not confirm is W0821.
fn refuted<'p, 'a, 'f>(
    judge: &Judge<'p, 'a, 'f>,
    p: &'p Prepared<'a, 'f>,
    c: &Counterexample,
) -> Diagnostic {
    let row = c
        .claim
        .strip_prefix(&format!("{}/", p.claim.name))
        .unwrap_or(&c.claim)
        .to_string();
    let n_i = crate::prepare::bits_of(&p.impl_m.input_layout) as usize;
    let is: Vec<Vec<bool>> = c.i.chunks(n_i.max(1)).map(<[bool]>::to_vec).collect();
    let parts = match confirm(judge, p, &row, &c.s, &is) {
        Ok(parts) if !parts.is_empty() => parts,
        Ok(_) => {
            return Diagnostic::new("W0821", format!("{DISAGREES}: row `{row}`"));
        }
        Err(e) => return Diagnostic::new("W0821", format!("{DISAGREES}: {e}")),
    };
    let mut detail = format!(
        "claim `{}` is refuted at row `{row}`: {}; state: {}",
        p.claim.name,
        parts.join(", "),
        leaves(&p.impl_m.state_layout, &c.s)
    );
    if row == "inv/step" || row == "refine" {
        for (t, i) in is.iter().enumerate() {
            detail.push_str(&format!(
                "; inputs[{}]: {}",
                t + 1,
                leaves(&p.impl_m.input_layout, i)
            ));
        }
    }
    detail.push_str("; ");
    detail.push_str(SPURIOUS_NOTE);
    Diagnostic::new("W0818", detail)
}

/// The code of a driver failure.
fn diagnose<'p, 'a, 'f>(
    judge: &Judge<'p, 'a, 'f>,
    p: &'p Prepared<'a, 'f>,
    f: Failure,
) -> Diagnostic {
    match f {
        Failure::Counterexample(c) => refuted(judge, p, &c),
        other => classify(other),
    }
}

/// The code of a driver failure that is not a counterexample.
fn classify(f: Failure) -> Diagnostic {
    match f {
        // Two readings of one obligation differ.
        Failure::Disagreement { message, .. } => {
            Diagnostic::new("W0821", format!("{DISAGREES}: {message}"))
        }
        Failure::Finding { code, message } => match code {
            Code::Hw01 | Code::Hw05 => Diagnostic::new("W0819", format!("no verdict: {message}")),
            Code::Hw06 => Diagnostic::new("W0820", format!("{UNREACHABLE_CONJUNCT}: {message}")),
            // (Both are W0820; the message only chooses the words.)
            Code::Hw07 if message.contains("is never selected") => {
                Diagnostic::new("W0820", format!("{UNREACHABLE_CLOCK}: {message}"))
            }
            Code::Hw07 => Diagnostic::new("W0820", format!("vacuous claim: {message}")),
            Code::Hw04 => Diagnostic::new("W0821", format!("certificate rejected: {message}")),
            _ => Diagnostic::new("W0821", format!("the engine cannot run: {message}")),
        },
        other => Diagnostic::new("W0821", format!("the engine cannot run: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load::with_document;
    use hw_proof::labels::forbidden_word_in;

    fn finding(code: Code, message: &str) -> Failure {
        Failure::Finding {
            code,
            message: message.to_string(),
        }
    }

    #[test]
    fn each_driver_failure_has_its_warrant_code() {
        for (failure, code, detail) in [
            (finding(Code::Hw01, "size"), "W0819", "no verdict: size"),
            (finding(Code::Hw05, "budget"), "W0819", "no verdict: budget"),
            (
                finding(Code::Hw06, "no control: none"),
                "W0820",
                UNREACHABLE_CONJUNCT,
            ),
            (
                Failure::Disagreement {
                    code: Some(Code::Hw06),
                    message: "a control".to_string(),
                },
                "W0821",
                DISAGREES,
            ),
            // The kind decides, not the words.
            (
                finding(Code::Hw06, "the model does not replay"),
                "W0820",
                UNREACHABLE_CONJUNCT,
            ),
            (
                finding(Code::Hw07, "clock count 2 is never selected"),
                "W0820",
                UNREACHABLE_CLOCK,
            ),
            (
                finding(Code::Hw07, "Inv is unsatisfiable"),
                "W0820",
                "vacuous claim",
            ),
            // A certificate with a flipped literal is refused by drat-check as HW04.
            (
                finding(Code::Hw04, "the checker refused the proof"),
                "W0821",
                "certificate rejected",
            ),
            (finding(Code::Hw10, "bad"), "W0821", "the engine cannot run"),
            (
                Failure::Disagreement {
                    code: None,
                    message: "the sides".to_string(),
                },
                "W0821",
                DISAGREES,
            ),
            (
                Failure::Internal("oops".to_string()),
                "W0821",
                "the engine cannot run",
            ),
        ] {
            let d = classify(failure);
            assert_eq!(d.code, code, "{d}");
            assert!(d.detail.contains(detail), "{d}");
            assert_eq!(forbidden_word_in(&d.to_string()), None, "{d}");
        }
        for s in [
            UNREACHABLE_CLOCK,
            UNREACHABLE_CONJUNCT,
            DISAGREES,
            SPURIOUS_NOTE,
        ] {
            assert_eq!(forbidden_word_in(s), None, "{s}");
        }
    }

    #[test]
    fn a_counterexample_the_evaluator_does_not_confirm_is_w0821() {
        let source = include_str!(
            "../../../../specs/fixtures/warrant-profile-machine-check-v1/pos-refines-two-clock.warrant"
        );
        let limits = DischargeLimits::default();
        with_document(source.as_bytes(), |file, checked| {
            with_prepared(file, checked, "acc_two_clock", &limits, |p| {
                let judge = Judge::new(p);
                // The all-zero point of a claim that holds violates nothing, on any row.
                for row in ["init", "inv/base", "inv/step", "refine", "other"] {
                    let c = Counterexample {
                        claim: format!("acc_two_clock/{row}"),
                        i: vec![false; 10],
                        s: vec![false; 11],
                        groups: Vec::new(),
                    };
                    let d = diagnose(&judge, p, Failure::Counterexample(Box::new(c)));
                    assert_eq!(d.code, "W0821", "{row}: {d}");
                    assert!(d.detail.starts_with(DISAGREES), "{d}");
                }
                // A point of the wrong shape cannot be replayed at all.
                let c = Counterexample {
                    claim: "acc_two_clock/refine".to_string(),
                    i: Vec::new(),
                    s: vec![false; 3],
                    groups: Vec::new(),
                };
                assert_eq!(refuted(&judge, p, &c).code, "W0821");
                Ok(())
            })
        })
        .unwrap()
        .unwrap();
    }

    /// Points that break a premise refute nothing; points that break a conclusion are named.
    #[test]
    fn the_evaluator_names_the_parts_a_point_violates() {
        // The counter with a step that does not wrap, against the one that does, and an
        // invariant that only the specification keeps.
        let source = COUNTER;
        let limits = DischargeLimits::default();
        with_document(source.as_bytes(), |file, checked| {
            with_prepared(file, checked, "same", &limits, |p| {
                let judge = Judge::new(p);
                let parts = |row: &str, n: u8, en: bool| {
                    let s = [n & 1 == 1, n & 2 == 2];
                    confirm(&judge, p, row, &s, &[vec![en]]).unwrap()
                };
                // I.init is n = 0; the invariant is n != 3.
                assert!(parts("init", 1, false).is_empty());
                assert!(parts("inv/base", 1, false).is_empty());
                assert!(parts("inv/step", 3, true).is_empty());
                assert!(parts("refine", 3, true).is_empty());
                assert_eq!(parts("inv/step", 2, true), ["inv/step: inv.0"]);
                assert_eq!(
                    parts("refine", 2, true),
                    [
                        "refine (b): inv at clock 1",
                        "refine (c): abs differs at clock 1"
                    ]
                );
                assert!(parts("refine", 0, true).is_empty());
                Ok(())
            })
        })
        .unwrap()
        .unwrap();
    }

    const COUNTER: &str = r#"warrant counter v1 profile machine
  record C(n: Bits<2>)
  record E(en: Bool)

  model up(s: C, e: E) -> C = if e.en then C(s.n + bits<2>(1)) else s
  model roll(s: C, e: E) -> C = (
    if e.en then (if s.n == bits<2>(2) then C(bits<2>(0)) else C(s.n + bits<2>(1))) else s)
  model init(s: C) -> Bool = s.n == bits<2>(0)
  model in_range(s: C) -> Bool = s.n != bits<2>(3)

  machine Spec:
    state C
    inputs E
    init init
    step roll

  machine Impl:
    state C
    inputs E
    init init
    step up
    inv in_range

  model wire(s: C) -> C = C(s.n)

  refines same:
    impl Impl
    spec Spec
    abs wire
    steps 1
"#;

    /// The miters take the wire map from the checker, so a map that is not what `abs` lowers
    /// to would compare the specification with the wrong state bits.
    #[test]
    fn a_wire_map_that_is_not_the_abstraction_is_w0821() {
        let source = include_str!(
            "../../../../specs/fixtures/warrant-profile-machine-check-v1/pos-refines-two-clock.warrant"
        );
        let limits = DischargeLimits::default();
        with_document(source.as_bytes(), |file, checked| {
            // Two bits exchanged; a map that is short; a map that points outside the state.
            let spoil: [fn(&mut Vec<u32>); 3] =
                [|m| m.swap(0, 1), |m| m.truncate(4), |m| m[0] = 99];
            for f in spoil {
                let mut bad = checked.clone();
                f(&mut bad.refinements.get_mut("acc_two_clock").unwrap().abs_map);
                let d =
                    discharge_checked(file, &bad, "acc_two_clock", "0", &limits, Hooks::default())
                        .unwrap_err();
                assert_eq!(d.code, "W0821", "{d}");
                assert!(d.detail.contains("wire map"), "{d}");
            }
        })
        .unwrap();
    }
}
