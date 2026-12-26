//! # differential — rank competing hypotheses (the MYCIN operation).
//!
//! [`lr_aggregate`](crate::lr_aggregate::lr_aggregate) answers **one**
//! question: "given the observed evidence, what is the posterior of
//! *this* conclusion?" It is single-hypothesis. But the canonical task
//! of MYCIN — and of any *differential* diagnosis, deal-vs-no-deal call,
//! or charge-selection — is comparative: **of these competing
//! hypotheses, which one, and how confidently over the runner-up?**
//!
//! Before this module the engine could score `acs`, `bacterial_meningitis`,
//! and `viral_meningitis` *independently* (three calls, three posteriors),
//! but nothing in the crate **ranked** them, computed the **margin** between
//! the leader and the runner-up, or told you whether that margin is
//! **robust** to the uncertainties still open in the case. That cross-
//! hypothesis decision is exactly the missing primitive a clinical
//! differential needs, and this module supplies it.
//!
//! ## What it computes
//!
//! Given a set of competing hypothesis terms (in adj-lang, the program's
//! `? h` query lines), [`differential`] runs LR aggregation for each,
//! sorts them by posterior log-odds, and emits a [`DifferentialDecision`]:
//!
//! - **`Determinate`** — the leader out-ranks the runner-up *even under the
//!   worst-case resolution of every open uncertainty* (the leader's VOI band
//!   pushed all the way down, the runner-up's all the way up). The argmax is
//!   safe to act on.
//! - **`Kickback`** — the leader's worst-case and the runner-up's best-case
//!   bands **cross**: an unresolved uncertainty could flip the ranking, so
//!   the framework recommends resolving it before committing. This is the
//!   cross-hypothesis analogue of
//!   [`LRAggregateResult::suggest_kickback`](crate::lr_aggregate::LRAggregateResult::suggest_kickback),
//!   which only looked *within* a single hypothesis.
//!
//! - **`Indeterminate`** — the ranking is not actionable: a predicate could
//!   not be evaluated, or nothing supports the leader ([`NO_SUPPORT_REASON`]).
//!
//! The decision is **argmax + sensitivity** — the ADJ65 uncertainty
//! primitive applied *between* hypotheses, not just inside one — and it is
//! deterministic and CPU-only: no softmax, no temperature, same input +
//! same KB ⇒ same ranking, byte-for-byte. Every ranked hypothesis carries
//! its full [`LRAggregateResult`] (proof DAG included), so the differential
//! is auditable end to end.
//!
//! ## Independence vs. mutual exclusivity
//!
//! The LR model scores each hypothesis from its *own* prior + likelihood
//! ratios — they are independent naive-Bayes posteriors, NOT a normalized
//! multinomial, because the rulebook never declared the hypotheses mutually
//! exclusive. We honour that: the **decision** uses the raw per-hypothesis
//! posteriors. We additionally report a `normalized_share` (posterior ÷ Σ
//! posteriors) as a *convenience* for a differential-style view, explicitly
//! flagged as assuming the listed hypotheses are exhaustive and mutually
//! exclusive — use it for display, not for the decision.

use logic_core::Term;

use crate::lr_aggregate::{lr_aggregate, LRAggregateResult, LrAggregateWarning};
use crate::UncertaintyMarkerId;
use crate::{enumerate_within, KnowledgeBase, Probability, SearchBudget};

/// The stable [`DifferentialDecision::Indeterminate`] reason for a leader
/// that nothing in the knowledge base supports (ADJ14, "The decision").
pub const NO_SUPPORT_REASON: &str = "no_support";

/// The stable [`DifferentialDecision::Indeterminate`] reason for a support
/// search that stopped before it could answer.
const SEARCH_LIMIT_REASON: &str = "search_limit_exceeded";

/// One hypothesis's place in the ranked differential, with its full
/// aggregation result (and therefore its proof DAG) preserved.
#[derive(Debug, Clone, PartialEq)]
pub struct RankedHypothesis {
    pub hypothesis: Term,
    /// `sigmoid(posterior_logit)` — the raw per-hypothesis posterior.
    pub posterior: f64,
    pub posterior_logit: f64,
    /// `posterior ÷ Σ posteriors` over the differential. CONVENIENCE
    /// ONLY: meaningful as a "share of belief" iff the hypotheses are
    /// exhaustive and mutually exclusive — which the LR model does not
    /// assume. Never used by the decision; provided for display.
    pub normalized_share: f64,
    /// The full single-hypothesis result, including the proof DAG, the
    /// warnings, and the active uncertainty reports.
    pub result: LRAggregateResult,
}

/// The comparative decision over a ranked differential.
#[derive(Debug, Clone, PartialEq)]
pub enum DifferentialDecision {
    /// No hypotheses were supplied.
    Empty,
    /// The leader out-ranks the runner-up robustly (or there is only one
    /// hypothesis). `margin_logit` is the log-odds gap to the runner-up
    /// (`f64::INFINITY` for a single hypothesis); `margin_posterior` is the
    /// gap in probability space.
    Determinate {
        leader: Term,
        posterior: f64,
        margin_posterior: f64,
        margin_logit: f64,
    },
    /// The ranking remains visible for audit, but it is not actionable: a
    /// numeric predicate could not be evaluated without narrowing an exact
    /// source, or nothing supports the leader ([`NO_SUPPORT_REASON`]).
    Indeterminate {
        leader: Term,
        posterior: f64,
        reason: String,
    },
    /// The leader's worst-case band and the runner-up's best-case band
    /// cross — an open uncertainty (or an exact tie) could flip the
    /// ranking. Resolve the recommended markers before committing.
    Kickback {
        leader: Term,
        runner_up: Term,
        margin_posterior: f64,
        margin_logit: f64,
        reason: String,
        /// Markers (across the leader and runner-up) ranked by VOI,
        /// largest first — resolve these to settle the ranking.
        recommended_resolutions: Vec<UncertaintyMarkerId>,
    },
}

/// A ranked differential plus its comparative decision.
#[derive(Debug, Clone, PartialEq)]
pub struct Differential {
    /// Hypotheses sorted by descending posterior log-odds (stable: ties
    /// keep the input order).
    pub ranked: Vec<RankedHypothesis>,
    pub decision: DifferentialDecision,
}

/// The `(lo_shift, hi_shift)` the active uncertainties could add to a
/// result's running log-odds — the worst-case (all markers resolve down)
/// and best-case (all resolve up) envelope. Mirrors the bounding in
/// [`LRAggregateResult::suggest_kickback`](crate::lr_aggregate::LRAggregateResult::suggest_kickback),
/// reused here to compare *across* hypotheses.
fn voi_band(result: &LRAggregateResult) -> (f64, f64) {
    let mut lo = 0.0;
    let mut hi = 0.0;
    for u in &result.uncertainties {
        if u.if_observed_logit_delta.is_empty() {
            continue;
        }
        let mn = u
            .if_observed_logit_delta
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min);
        let mx = u
            .if_observed_logit_delta
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        lo += mn;
        hi += mx;
    }
    (lo, hi)
}

/// Clause attempts and term nodes the support gate's searches may examine
/// between them. A knowledge base is untrusted input: the depth caps alone do
/// not stop a search that goes wide, or one unification over shared bindings.
const SUPPORT_WORK: u64 = 20_000_000;
/// Proof steps and term nodes one support search may hold.
const SUPPORT_KEPT: u64 = 2_000_000;
/// Largest goal or answer a support search follows.
const SUPPORT_TERM_NODES: usize = 10_000;

/// What the support gate found for the hypotheses tied for the top.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Support {
    Found,
    Absent,
    /// A search stopped early and no other hypothesis was shown to be backed.
    /// This is neither "supported" nor "unsupported".
    GaveUp,
}

/// Does anything in `kb` back one of these hypotheses? A prior or a fired LR
/// clause shows up as a step in the aggregation's proof; otherwise the
/// hypothesis must be an observed fact or derivable by rules.
///
/// The free checks run over every hypothesis before any search does, so a
/// runaway search cannot hide support that needed none. Each search then gets
/// an equal share of [`SUPPORT_WORK`], so a runaway one cannot starve the rest
/// and the answer does not depend on the order the queries were written in.
fn top_support(top: &[&RankedHypothesis], kb: &KnowledgeBase) -> Support {
    let backed_without_search = top.iter().any(|ranked| {
        ranked
            .result
            .dag
            .proofs
            .iter()
            .any(|proof| !proof.steps.is_empty())
            || kb.facts_for(&ranked.hypothesis).iter().any(|fact| {
                fact.probability == Probability::Certain && fact.term == ranked.hypothesis
            })
    });
    if backed_without_search {
        return Support::Found;
    }

    let share = SUPPORT_WORK / top.len().max(1) as u64;
    let mut gave_up = false;
    for ranked in top {
        let mut budget = SearchBudget {
            work: share,
            kept: SUPPORT_KEPT,
            max_term_nodes: SUPPORT_TERM_NODES,
        };
        let dag = enumerate_within(&ranked.hypothesis, kb, &mut budget);
        gave_up |= dag.truncated;
        if dag
            .proofs
            .iter()
            .any(|proof| crate::proof_confidence(proof, kb) > 0.0)
        {
            return Support::Found;
        }
    }
    if gave_up {
        Support::GaveUp
    } else {
        Support::Absent
    }
}

/// Run a differential over `hypotheses` against `kb`.
///
/// Each hypothesis is scored with [`lr_aggregate`]; the results are sorted
/// by descending posterior log-odds (stable on ties), and the top two are
/// compared under their VOI bands to decide [`DifferentialDecision`].
///
/// **Complexity**: `O(H · (C + J·E))` — one linear LR aggregation per
/// hypothesis, plus, when nothing else backs a top-tied hypothesis, budgeted
/// SLD searches for them. No model calls.
pub fn differential(hypotheses: &[Term], kb: &KnowledgeBase) -> Differential {
    if hypotheses.is_empty() {
        return Differential {
            ranked: Vec::new(),
            decision: DifferentialDecision::Empty,
        };
    }

    // Score each hypothesis (preserve full results / proof DAGs).
    let mut scored: Vec<(Term, LRAggregateResult)> = hypotheses
        .iter()
        .map(|h| (h.clone(), lr_aggregate(h, kb)))
        .collect();

    // Stable sort by descending posterior log-odds. `sort_by` is stable in
    // Rust, so equal-logit hypotheses keep their input order — the decision
    // then flags a zero-margin leader as a Kickback rather than picking
    // arbitrarily.
    scored.sort_by(|a, b| {
        b.1.posterior_logit
            .partial_cmp(&a.1.posterior_logit)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let sum_posteriors: f64 = scored.iter().map(|(_, r)| r.posterior).sum();
    let ranked: Vec<RankedHypothesis> = scored
        .iter()
        .map(|(h, r)| RankedHypothesis {
            hypothesis: h.clone(),
            posterior: r.posterior,
            posterior_logit: r.posterior_logit,
            normalized_share: if sum_posteriors > 0.0 {
                r.posterior / sum_posteriors
            } else {
                0.0
            },
            result: r.clone(),
        })
        .collect();

    // Single hypothesis: nothing to compare against — determinate by
    // construction, infinite margin.
    let predicate_failure_reason = ranked.iter().find_map(|ranked| {
        ranked
            .result
            .warnings
            .iter()
            .find_map(|warning| match warning {
                LrAggregateWarning::PredicatePrecisionLoss { .. } => {
                    Some("a predicate depends on a precision-lost numeric value".to_string())
                }
                LrAggregateWarning::PredicateEvaluationError { detail, .. } => Some(format!(
                    "a predicate threshold could not be evaluated: {detail}"
                )),
                _ => None,
            })
    });
    if let Some(reason) = predicate_failure_reason {
        let leader = &ranked[0];
        return Differential {
            decision: DifferentialDecision::Indeterminate {
                leader: leader.hypothesis.clone(),
                posterior: leader.posterior,
                reason,
            },
            ranked,
        };
    }

    // Support gate (ADJ14, "The decision"). With no prior and nothing fired,
    // `lr_aggregate` reports the uniform default, logit 0 = posterior 0.5.
    // That number is the absence of information, not a finding, so it can
    // never be acted on:
    //
    //   what backs the hypothesis            supported?
    //   -----------------------------------  ----------
    //   a `prior`                               yes
    //   a fired contribution/joint/predicate    yes
    //   an observed fact or an SLD proof        yes
    //   only unfired clauses, or nothing        no
    //
    // Only the hypotheses tied for the top matter: if none of them is
    // supported, the argmax is a default. If any one is, we fall through and
    // the ordinary margin test applies (a tie still kicks back), so the
    // verdict does not depend on the order the queries were written in.
    // Asking for an SLD proof is a search, so it is done only here.
    let top_logit = ranked[0].posterior_logit;
    let top: Vec<&RankedHypothesis> = ranked
        .iter()
        .take_while(|r| r.posterior_logit == top_logit)
        .collect();
    let unsupported_reason = match top_support(&top, kb) {
        Support::Found => None,
        Support::Absent => Some(NO_SUPPORT_REASON),
        Support::GaveUp => Some(SEARCH_LIMIT_REASON),
    };
    if let Some(reason) = unsupported_reason {
        let leader = &ranked[0];
        return Differential {
            decision: DifferentialDecision::Indeterminate {
                leader: leader.hypothesis.clone(),
                posterior: leader.posterior,
                reason: reason.to_string(),
            },
            ranked,
        };
    }

    if ranked.len() == 1 {
        let leader = &ranked[0];
        return Differential {
            decision: DifferentialDecision::Determinate {
                leader: leader.hypothesis.clone(),
                posterior: leader.posterior,
                margin_posterior: leader.posterior,
                margin_logit: f64::INFINITY,
            },
            ranked,
        };
    }

    let leader = &scored[0];
    let runner_up = &scored[1];
    let margin_logit = leader.1.posterior_logit - runner_up.1.posterior_logit;
    let margin_posterior = leader.1.posterior - runner_up.1.posterior;

    // Robustness: does the leader still win when its uncertainties resolve
    // as unfavourably as possible AND the runner-up's resolve as favourably
    // as possible? (A conservative outer envelope — each marker optimised
    // independently — so a `Determinate` here never over-claims.)
    let leader_worst = leader.1.posterior_logit + voi_band(&leader.1).0;
    let runner_best = runner_up.1.posterior_logit + voi_band(&runner_up.1).1;

    let decision = if margin_logit > 0.0 && leader_worst > runner_best {
        DifferentialDecision::Determinate {
            leader: leader.0.clone(),
            posterior: leader.1.posterior,
            margin_posterior,
            margin_logit,
        }
    } else {
        let reason = if margin_logit <= 0.0 {
            "top two hypotheses are tied on posterior log-odds".to_string()
        } else {
            "an unresolved uncertainty could lift the runner-up past the leader".to_string()
        };
        // Union of the two contenders' active-uncertainty markers, ranked
        // by VOI (largest range first).
        let mut markers: Vec<(UncertaintyMarkerId, f64)> = leader
            .1
            .uncertainties
            .iter()
            .chain(runner_up.1.uncertainties.iter())
            .map(|u| (u.marker_id, u.voi_logit_range))
            .collect();
        markers.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        markers.dedup_by_key(|(id, _)| *id);
        DifferentialDecision::Kickback {
            leader: leader.0.clone(),
            runner_up: runner_up.0.clone(),
            margin_posterior,
            margin_logit,
            reason,
            recommended_resolutions: markers.into_iter().map(|(id, _)| id).collect(),
        }
    };

    Differential { ranked, decision }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compute::{compute, ComputeExpr, ComputeOp};
    use crate::lr_aggregate::{
        CmpOp, ContributionClause, PredicateContributionClause, PriorClause, UncertaintyMarker,
    };
    use crate::{BodyLiteral, Fact, KnowledgeBase, Rule};
    use logic_core::{atom, compound, LogicVar};

    fn approx_eq(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() < tol
    }

    /// A clear leader with no open uncertainty is Determinate, and the
    /// ranking + margin are reported.
    #[test]
    fn clear_leader_is_determinate() {
        let mut kb = KnowledgeBase::new();
        // bacterial: 0.5 prior + strong observed finding (LR 10) → logit 2.30
        kb.add_prior(PriorClause::from_probability(atom("bacterial"), 0.5))
            .unwrap();
        kb.add_contribution(ContributionClause::from_lr(
            atom("bacterial"),
            compound("csf", vec![atom("neutrophilic")]),
            10.0,
        ));
        // viral: 0.5 prior + weak observed finding (LR 2) → logit 0.69
        kb.add_prior(PriorClause::from_probability(atom("viral"), 0.5))
            .unwrap();
        kb.add_contribution(ContributionClause::from_lr(
            atom("viral"),
            compound("csf", vec![atom("neutrophilic")]),
            2.0,
        ));
        kb.add_fact(Fact::certain(compound("csf", vec![atom("neutrophilic")])));

        let diff = differential(&[atom("bacterial"), atom("viral")], &kb);
        assert_eq!(diff.ranked.len(), 2);
        assert_eq!(diff.ranked[0].hypothesis, atom("bacterial"));
        match diff.decision {
            DifferentialDecision::Determinate {
                leader,
                margin_logit,
                ..
            } => {
                assert_eq!(leader, atom("bacterial"));
                // logit gap ≈ ln(10) - ln(2) = ln(5) ≈ 1.609
                assert!(approx_eq(margin_logit, (5.0_f64).ln(), 1e-6));
            }
            other => panic!("expected Determinate, got {other:?}"),
        }
        // normalized_share sums to ~1 over the differential.
        let total: f64 = diff.ranked.iter().map(|r| r.normalized_share).sum();
        assert!(approx_eq(total, 1.0, 1e-9));
        // Each ranked hypothesis kept its proof DAG.
        assert!(diff.ranked.iter().all(|r| !r.result.dag.proofs.is_empty()));
    }

    /// When an unresolved uncertainty could lift the runner-up past the
    /// leader, the differential kicks back rather than committing.
    #[test]
    fn close_call_within_voi_kicks_back() {
        let mut kb = KnowledgeBase::new();
        // Leader bacterial: tiny edge (LR 1.2 observed) → logit ≈ 0.18
        kb.add_prior(PriorClause::from_probability(atom("bacterial"), 0.5))
            .unwrap();
        kb.add_contribution(ContributionClause::from_lr(
            atom("bacterial"),
            atom("seen"),
            1.2,
        ));
        kb.add_fact(Fact::certain(atom("seen")));
        // Leader has an OPEN uncertainty that could pull it DOWN a lot:
        // an unobserved finding with LR 0.2 (log ≈ -1.61).
        kb.add_contribution(ContributionClause::from_lr(
            atom("bacterial"),
            atom("ct_finding_absent"),
            0.2,
        ));
        kb.add_uncertainty_marker(UncertaintyMarker::new(
            atom("bacterial"),
            vec![atom("ct_finding_absent")],
        ));

        // Runner-up viral: just behind (prior only) but has an OPEN
        // uncertainty that could pull it UP a lot (LR 5, log ≈ 1.61).
        kb.add_prior(PriorClause::from_probability(atom("viral"), 0.5))
            .unwrap();
        kb.add_contribution(ContributionClause::from_lr(
            atom("viral"),
            atom("pcr_pos"),
            5.0,
        ));
        kb.add_uncertainty_marker(UncertaintyMarker::new(atom("viral"), vec![atom("pcr_pos")]));

        let diff = differential(&[atom("bacterial"), atom("viral")], &kb);
        // bacterial leads on point estimate...
        assert_eq!(diff.ranked[0].hypothesis, atom("bacterial"));
        // ...but the bands cross, so the engine kicks back.
        match diff.decision {
            DifferentialDecision::Kickback {
                leader,
                runner_up,
                recommended_resolutions,
                ..
            } => {
                assert_eq!(leader, atom("bacterial"));
                assert_eq!(runner_up, atom("viral"));
                assert!(!recommended_resolutions.is_empty());
            }
            other => panic!("expected Kickback, got {other:?}"),
        }
    }

    /// A single-hypothesis differential is determinate with infinite margin.
    #[test]
    fn single_hypothesis_is_determinate() {
        let mut kb = KnowledgeBase::new();
        kb.add_prior(PriorClause::from_probability(atom("acs"), 0.3))
            .unwrap();
        let diff = differential(&[atom("acs")], &kb);
        match diff.decision {
            DifferentialDecision::Determinate {
                leader,
                margin_logit,
                ..
            } => {
                assert_eq!(leader, atom("acs"));
                assert!(margin_logit.is_infinite());
            }
            other => panic!("expected Determinate, got {other:?}"),
        }
    }

    #[test]
    fn predicate_precision_warning_makes_single_hypothesis_indeterminate() {
        let mut kb = KnowledgeBase::new();
        kb.add_prior(PriorClause::from_probability(atom("decision"), 0.10))
            .unwrap();
        kb.add_predicate_contribution(PredicateContributionClause::from_lr(
            atom("decision"),
            "measurement",
            CmpOp::Ge,
            0.0,
            1e6,
        ));
        let measurement = compute("measurement", &ComputeExpr::Lit(0.0), &kb)
            .unwrap()
            .with_precision_loss(true);
        kb.add_derived(measurement);

        let diff = differential(&[atom("decision")], &kb);
        assert!(matches!(
            diff.decision,
            DifferentialDecision::Indeterminate { .. }
        ));
    }

    #[test]
    fn predicate_threshold_error_makes_single_hypothesis_indeterminate() {
        let mut kb = KnowledgeBase::new();
        kb.add_prior(PriorClause::from_probability(atom("decision"), 0.10))
            .unwrap();
        kb.add_fact(Fact::certain(compound(
            "measurement",
            vec![logic_core::int(5)],
        )));
        kb.add_predicate_contribution(PredicateContributionClause::from_lr_expr(
            atom("decision"),
            "measurement",
            CmpOp::Ge,
            ComputeExpr::Bin(
                ComputeOp::Div,
                Box::new(ComputeExpr::Lit(1.0)),
                Box::new(ComputeExpr::Lit(0.0)),
            ),
            1e6,
        ));

        let diff = differential(&[atom("decision")], &kb);
        assert!(matches!(
            diff.decision,
            DifferentialDecision::Indeterminate { .. }
        ));
        assert!(diff.ranked[0]
            .result
            .warnings
            .iter()
            .any(|warning| matches!(warning, LrAggregateWarning::PredicateEvaluationError { .. })));
    }

    fn assert_no_support(diff: &Differential) {
        match &diff.decision {
            DifferentialDecision::Indeterminate { reason, .. } => {
                assert_eq!(reason, NO_SUPPORT_REASON)
            }
            other => panic!("expected Indeterminate(no_support), got {other:?}"),
        }
    }

    /// The `? flu` probe: nothing in the KB can conclude the hypothesis, so
    /// the uniform default of 0.5 must not be reported as a decision.
    #[test]
    fn single_unsupported_hypothesis_is_indeterminate() {
        let kb = KnowledgeBase::new();
        assert_no_support(&differential(&[atom("flu")], &kb));
    }

    /// A declared contribution whose evidence was never observed adds
    /// nothing, so it is not support either.
    #[test]
    fn unfired_contribution_is_not_support() {
        let mut kb = KnowledgeBase::new();
        kb.add_contribution(ContributionClause::from_lr(atom("flu"), atom("fever"), 5.0));
        assert_no_support(&differential(&[atom("flu")], &kb));
    }

    #[test]
    fn all_unsupported_hypotheses_are_indeterminate_not_a_tie() {
        let kb = KnowledgeBase::new();
        assert_no_support(&differential(&[atom("flu"), atom("cold")], &kb));
    }

    /// The unsupported default (0.5) out-ranks a hypothesis the rulebook
    /// argues AGAINST. It must not win by default.
    #[test]
    fn unsupported_leader_over_supported_runner_up_is_indeterminate() {
        let mut kb = KnowledgeBase::new();
        kb.add_prior(PriorClause::from_probability(atom("cold"), 0.2))
            .unwrap();
        assert_no_support(&differential(&[atom("flu"), atom("cold")], &kb));
    }

    /// A supported leader still wins over an unsupported runner-up.
    #[test]
    fn supported_leader_over_unsupported_runner_up_is_determinate() {
        let mut kb = KnowledgeBase::new();
        kb.add_prior(PriorClause::from_probability(atom("cold"), 0.8))
            .unwrap();
        let diff = differential(&[atom("flu"), atom("cold")], &kb);
        assert!(matches!(
            diff.decision,
            DifferentialDecision::Determinate { .. }
        ));
    }

    /// A tie between a supported and an unsupported hypothesis is a tie
    /// (kickback), whichever order the queries were written in.
    #[test]
    fn tie_with_a_supported_hypothesis_kicks_back_in_either_order() {
        let mut kb = KnowledgeBase::new();
        kb.add_prior(PriorClause::from_probability(atom("cold"), 0.5))
            .unwrap();
        for order in [["flu", "cold"], ["cold", "flu"]] {
            let diff = differential(&[atom(order[0]), atom(order[1])], &kb);
            assert!(matches!(
                diff.decision,
                DifferentialDecision::Kickback { .. }
            ));
        }
    }

    /// A hypothesis the KB proves outright (a fact) has support even with no
    /// likelihood-ratio clause at all.
    #[test]
    fn provable_hypothesis_without_lr_clauses_keeps_its_decision() {
        let mut kb = KnowledgeBase::new();
        kb.add_fact(Fact::certain(atom("flu")));
        let diff = differential(&[atom("flu")], &kb);
        assert!(matches!(
            diff.decision,
            DifferentialDecision::Determinate { .. }
        ));
    }

    /// Four joined goals that never succeed: shallow, but far too wide to
    /// finish.
    fn runaway_kb() -> KnowledgeBase {
        let mut kb = KnowledgeBase::new();
        for i in 0..200 {
            kb.add_fact(Fact::certain(compound("d", vec![atom(format!("x{i}"))])));
        }
        let var = |name| Term::Var(LogicVar::fresh(Some(name)));
        let (a, b, c) = (var("A"), var("B"), var("C"));
        kb.add_rule(Rule::certain(
            atom("h"),
            vec![
                BodyLiteral::Pos(compound("d", vec![a.clone()])),
                BodyLiteral::Pos(compound("d", vec![b.clone()])),
                BodyLiteral::Pos(compound("d", vec![c.clone()])),
                BodyLiteral::Pos(compound("nope", vec![a, b, c])),
            ],
        ));
        kb
    }

    #[test]
    fn a_support_search_that_gives_up_is_neither_support_nor_absence() {
        let diff = differential(&[atom("h")], &runaway_kb());
        assert!(matches!(
            diff.decision,
            DifferentialDecision::Indeterminate { reason, .. } if reason == SEARCH_LIMIT_REASON
        ));
    }

    #[test]
    fn a_runaway_search_does_not_starve_the_next_one() {
        let mut kb = runaway_kb();
        kb.add_fact(Fact::certain(atom("seen")));
        kb.add_rule(Rule::certain(
            atom("derived"),
            vec![BodyLiteral::Pos(atom("seen"))],
        ));
        for order in [["h", "derived"], ["derived", "h"]] {
            let diff = differential(&[atom(order[0]), atom(order[1])], &kb);
            assert!(
                matches!(diff.decision, DifferentialDecision::Kickback { .. }),
                "{order:?}: {:?}",
                diff.decision
            );
        }
    }

    #[test]
    fn an_observed_hypothesis_needs_no_support_search() {
        let mut kb = runaway_kb();
        kb.add_fact(Fact::certain(atom("seen")));
        let diff = differential(&[atom("h"), atom("seen")], &kb);
        assert!(
            matches!(diff.decision, DifferentialDecision::Kickback { .. }),
            "{:?}",
            diff.decision
        );
    }

    /// No hypotheses → Empty.
    #[test]
    fn empty_differential() {
        let kb = KnowledgeBase::new();
        let diff = differential(&[], &kb);
        assert!(diff.ranked.is_empty());
        assert_eq!(diff.decision, DifferentialDecision::Empty);
    }

    /// An exact tie on posterior log-odds kicks back (the engine never
    /// silently picks one of two equal leaders).
    #[test]
    fn exact_tie_kicks_back() {
        let mut kb = KnowledgeBase::new();
        kb.add_prior(PriorClause::from_probability(atom("a"), 0.4))
            .unwrap();
        kb.add_prior(PriorClause::from_probability(atom("b"), 0.4))
            .unwrap();
        let diff = differential(&[atom("a"), atom("b")], &kb);
        assert!(matches!(
            diff.decision,
            DifferentialDecision::Kickback { .. }
        ));
    }
}
