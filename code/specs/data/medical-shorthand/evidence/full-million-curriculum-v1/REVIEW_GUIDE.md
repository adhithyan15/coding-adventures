# Reviewing the medical reader and CPU audit trail

The [completed experiment](README.md) retains all measured results and failures.
`RUN.json` preserves its historical launch stage; `RUN_COMPLETE.json` records
actual completion and separate selected/final training exposure.

This is a research demonstration with assistant-authored synthetic labels and
unconfirmed draft medical rules. Review the interpretation and the medical
rules separately. A successful replay verifies a saved computation; it does
not establish that an inference or guideline is medically correct.

For a short first review, open `validation/development-controls.json` and
`validation/error-analysis.json`. The former contains previously used controls
for questions, uncertainty, observed negative results, family/history scope and
conflicting findings. The latter retains the first twenty new-test grounded
failures without filtering for clinical interest. These are development controls
and synthetic errors, not independently adjudicated patient cases.

For each example, check the intended frames as well as the actual prediction:

- Does the cited text support the observation or question? Would the shorthand
  have another plausible meaning without more context?
- Are subject, current versus historical time, denial, uncertainty and questions
  represented correctly? An observed negative result differs from a denial.
- Do the exact UTF-8 byte spans include the qualifiers needed for that meaning?
  A structurally valid quote can still support the wrong interpretation.
- Does CPU terminology grounding correct an alias appropriately, or hide an
  upstream reader error? Raw and grounded outputs are retained separately.

The native cases under `native/` preserve actual source events, reader assets,
raw interpretations, normalization, projections, questions, ADJ programs,
results and provenance verification. Start with `bacteremia`, `scope`, `conflict`
and `dependency`. Then compare `typed-followup` and `rule-revision` with their
parents. The typed answer is a supplied demonstration input; it is not a finding
inferred from the original prose. The explicit adult research profile in selected
cases is also a supplied input, not evidence of successful age extraction.

A clinician can review extraction/state mistakes without endorsing infectious
disease recommendations. Specialist review is still needed for clinical scope,
dependencies, likelihood ratios, exclusions, treatment coverage, dosing and
guideline currency. Draft LR outputs are uncalibrated and doses illustrative.
Record a correction against the exact source/event or CAS rule identity, its
reason, supporting primary source and proposed replacement. Preserve the old
epoch so the changed result remains explainable.

For engineering review, `validation/archive-validation.json` records cold replay
from a fresh private ZIP extraction. Replay requires Python stdlib and the exact
two Linux binary hashes in each case manifest; binaries are not bundled. Use
the captured `frozen-runtime/` and private directories with `umask 077`. Git
checkout permissions alone do not satisfy the private CAS-directory contract.
Different native builds require fresh case epochs. See the training-kit README
for complete commands and the numerical environment required for exact resume.

For study review, use `training/report.json` and all eight saved raw/grounded
prediction files. The original test was exposed during earlier error analysis
and is secondary regression data. The new holdout mixes targeted formats and
fresh scenarios from the original grammar; inspect both strata. Shared language
components, the 58-concept vocabulary and the 128-byte event limit constrain the
claim. The combined update does not isolate the effects of full coverage and
targeted augmentation. Neither synthetic F1 nor byte validity establishes medical
accuracy or equivalence to a frontier model.

Read `validation/development-audit.json` and the compressed complete development
predictions too. Distinct target layout families score much worse on development
than test: grounded targeted-development F1 regresses from 28.23% to 19.51%,
despite 93.02% targeted-test F1. Inspect the retained first twenty development
failures for metadata span and subject/time binding problems. The strong fresh
test result does not resolve this substantial weakness.
