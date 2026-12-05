---
title: The LLM decomposes, the engine decides, and the honest nulls
date: 2026-12-15
excerpt: Adjudication is our research line on letting a language model turn text into a typed structure while a deterministic engine makes the decision. Here is the design, the measured gap on a small local model, and the results that went against us.
---

# The LLM decomposes, the engine decides, and the honest nulls

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

Adjudication is our research line on one idea: a language model may turn text
into a typed, byte-provenanced intermediate form, and a deterministic engine
(logic, constraints, a computer algebra system) makes the decision. At answer
time there are no model calls. Its status is **Research**. It has measured
results, some of them negative, and it is not a product. This post gives the
design, the best-looking numbers with their limits stated, and then the results
that went against us, because those are the reason we trust the rest.

Figures are as of `aa4440111d` on main.

## The design in one paragraph

The framework overview (PR #2652, merged 2026-05-11) defines a typed IR above
the repository's logic, constraint and symbolic VMs. Every node carries a
mandatory source span, polarity and modality, and four checker passes (coverage,
polarity and modality, round-trip entailment, adversarial verifier) are meant to
rule out specific failure classes before the engine runs. Clarification is a
first-class output, and the audit trail is data, not an after-the-fact
explanation. The PR's own description is blunt about scope: documentation only,
not implementation-ready, with LLM soundness, non-codifiable knowledge,
calibration and adversarial robustness listed as out of scope.

The central guarantee is that every byte of the input is accounted for: either
covered by a typed element or explicitly discarded with a reason. That guarantee
is where the first negative result lives.

## Negative result 1: the guarantee was not enforced

PR #3087 (2026-05-13) is titled "foundational reset", and its description says
why: an audit had found that "the framework's central guarantee — every byte
accounted for — is not currently enforced". The evidence it lists, from
`code/specs/ADJ25-hierarchical-decomposition.md`:

- Rulebooks from two earlier experiments (ADJ15 and ADJ17) had been accepted with
  a "tentative" trust level even though the framework's own coverage checker had
  rejected them. All five ADJ15 elicitations failed strict coverage.
- A typed-quantity retry loop (ADJ24) still left 64% of source literals
  flattened into atom names, because a tiling check that only looks at spans
  accepts a name that smuggles source text inside it.
- The earlier benchmark measured verdict accuracy, not whether the decomposition
  was correct.

ADJ25 superseded three earlier specs wholesale, demoted two checks from gating to
audit-only, and paused the downstream work until decomposition converged. It
replaced flat tiling with a hierarchy (document, sentence, phrase, claim, typed
component) with coverage checked at every parent-to-child boundary.

The foundation bench that was meant to unblock everything did not.
`ADJ29-per-level-retry-budget-bench-results.md` reports 0 of 40 cells fully
passing (8 source declarations by 5 local models), with total coverage gaps
falling from 316 to 251 when retry budgets were set per level, at 56% more
wallclock. ADJ30 then tested the obvious next step, doubling one level's retry
budget, and recorded "hypothesis falsified": zero cells closed, two regressions
and one output that no longer parsed. ADJ32 falsified a prompt change. ADJ34
added a deterministic fallback that eliminated one failure kind (5 occurrences
to 0) and, on a 6-cell re-run, increased the total gap count from 11 to 16, because
the synthesised nodes cascaded into other failure kinds at deeper levels. Its
gating section still reads "Zero cells fully passing. Tier 1 unblock requires
5/40". The next spec on main, ADJ36, changed course: it ran the pipeline end to end with a
larger hosted model as the extractor, in place of the local models the foundation
bench "is still tuning". We found no later spec that reports the gate met.

## What the decomposition-only design does buy

Where the model's only job is to transcribe, the engine's behaviour is a pure
function of what the model wrote. A recorded run in
`code/specs/data/adj-constraints-decompose-run/FINDINGS.md` used a local 8B model
on four constraint word problems. The engine matched the reference on 3 of 4, with
zero answer-time model calls and zero fabricated answers. The fourth is the useful
one: the model wrote an inequality where the problem called for an equality, and
the engine returned `unsupported` rather than inventing a number. The file itself
says it is "not a benchmark": one model, one prompt, four cases.

The larger measurement is the ladder (`code/specs/ADJ-LADDER.md`). Each rung is a
set of synthetic, self-authored multiple-choice items, and the real-model runs used
20 per rung. Arm A is a small local
model alone (Gemma-3-4b, greedy). Arm B is the same model writing an ADJ program
that the engine evaluates. A model-written formula must pass a gate: every number
in it must appear in the question, or Arm B abstains on that item. The model may
write the recipe but never the answer. The seven committed real-model scorecards
in `code/specs/data/adj-ladder/` give:

| Rung (n = 20 each) | Model alone | Model + engine |
|---|---|---|
| Arithmetic (rung 0) | 60% | 95% |
| Constraint feasibility | 65% | 100% |
| Optimisation witness | 30% | 100% |
| Linear systems | 10% | 70% |

The other three scorecards (quadratic roots, cubic roots, derived probability)
show the same direction with smaller gaps. Across all seven, Arm B made zero wrong
selections. Misses were abstentions: one on rung 0 (a decomposition error) and six
on linear systems. Those six are labelled in the scorecard as an engine gap, a
faithful program for which the engine could not yet select a result. We kept them
in the table instead of rounding the rung up.

Limits that matter. The items are written by us, not drawn from an external exam,
and n = 20 is small. The higher-numbered rungs (up to rung 157) report results only
in cached mode, which feeds the engine each item's own formula with no model in the
loop, so they test the engine only and must not be read as model results. The "model alone"
arm is one small local model, so the gap says little about a frontier model.

## Negative result 2: a metric that measured formatting

A later experiment (ADJ99, 100 items, four arms) scored "defensibility" with a
blind LLM judge, and its headline hypothesis for the larger model came out
falsified. The rescore (PR #5261) found two flaws in
`code/specs/data/adj99-hle100-run/analysis/rescore/RESCORE_FINDINGS.md`. First, the
framework arms emitted a citation-shaped structure and the plain arms emitted
prose, so one regular expression identified the arm 100% of the time (197 of 197
in each group). The judge was not blind. Second, the rubric rewarded how many
claims were attributed to a source, not whether the answer exposed the premise it
depended on, and 70.3% (109 of 155) of the answers the old rubric scored 4 or higher
were wrong.

Under a new rubric with the format chrome stripped, the mean-score gap between the
framework and plain arms on the larger model went from −0.11 to +0.45 (0 to 5 scale). A second,
different judge model reproduced +0.45 on that pair
(`w5-crossjudge/FINDINGS.md`). One caveat: the new rubric arrived in the rescore
PR itself, which was opened because the old result was judged to measure the wrong
thing, so this is a corrected measurement, not a pre-registered confirmation. The lesson that came out of it
(`lessons.d/adj-benchmarks-output-format-leaks-the-arm-and-can-invert-a-blind.md`,
PR #5264) is that a style difference between arms can invert a conclusion, so
normalise format before any judge sees it.

## Negative result 3: the headline experiment came back null

Paper 1's central experiment (PR #5311, merged 2026-06-10) was pre-registered, and
its spec says a null must be reportable. The question was whether the framework's
trail lets a reviewer find an error more often than plain prose does. With the
format confound removed (arm classification by regex fell from 100% to 51%, chance
level) and a strong prose baseline, the pooled paired difference was −0.097 with a
95% interval of (−0.31, 0.10). Of 45 scorable matched items the framework was
better on 10, plain on 10, tied on 25
(`code/specs/data/e2-correctability/FINDINGS.md`). An earlier 5-of-5 versus 2-of-5
result did not survive normalisation and a larger n.

The same findings file reframes the claim. What it marks as supported is fixing
and propagating: one edited fact persists under re-derivation and reaches dependent
cases at zero answer-time model calls, which stateless prose cannot do. Its evidence
is a few worked cases (one override on a clinical fact table, three held-out cases
on a tax rulebook, and a seven-case override study on one policy), and it calls the
asymmetry with prose "structural, not empirical". We treat it as a design property
with some support, not a result of the same weight as the null.

Two more things came out of that run. The audit flagged three "wrong" solutions
whose reference answer was itself wrong; the paired design, in which both arms
face the same items, is what keeps that noise from biasing the difference. And
the findings concede that the null is on open-ended
reasoning; a structured-domain version, where the error is a discrete fact, is
listed as not yet run.

## Negative result 4: an unconstrained model missed it too, once

PR #4978 (2026-06-04) added the control arm that an earlier spec had flagged as
missing: a frontier model with no framework, on one published clinical case where
the condition was in fact present. The ungrounded framework arm and the plain model
both reasoned their way to excluding it (1% and 3 to 5%). Only the arm using a
byte-grounded corpus, which takes a published base rate and applies a published
likelihood ratio mechanically, kept it on the table (0.28 rising to 0.89 after
imaging). The PR states the scope itself: n = 1, "an existence proof, not a rate",
with the rule-out and high-risk cases still owed (`code/specs/ADJ55-provenance-first-corpus.md`
section 5).

## Negative result 5: our own citations

The standard library of small fact tables carries citations to source text. PR
#14047 (2026-09-02) records an automated loop's repair of them, and in its own
words includes a citation the loop fabricated: while writing a repair for
fabricated citations, it wrote a source sentence "from what I knew" about a
scientific discovery, and that sentence was not on the page. The corrected rule
the PR states is that every citation string must come from an extraction, including
ones written while confident, because confidence is when the check gets skipped.
The same PR measured two defect screens that did not overlap at all (33 members and
12 members, none in both) and says the true population is larger than either and
cannot be bounded. We have not closed this.

## What exists, and what to claim

The command-line driver `adj-lang-cli` (version 0.37.0 in its `Cargo.toml`) takes a
program, runs the engine on the CPU, and emits a decision with a byte-cited proof as
JSON. Its CI test re-solves the committed model outputs with no model present
(`adj-lang-cli/tests/decompose_run.rs`), so the engine half is deterministic and
asserted, and the model half is recorded but not asserted.

Our status for the whole line is Research. Supported: on small self-authored rung
sets, a small local model plus the engine made no wrong selections, and a
transcription error becomes a legible abstention. Not supported: a strict
byte-coverage pass on the foundation matrix, and a localisation advantage from the
trail. For external benchmarks we removed item text in PR #20603 under
`code/specs/data/BENCHMARK-CONTENT-POLICY.md`, which keeps aggregates, analysis
code and our own findings.
