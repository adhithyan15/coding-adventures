# Completed layout repair v2 on CPU

The 233,875-parameter reader completed all 43,750 CPU updates. Fresh development
selected the final checkpoint after complete training coverage. On the new
4,096-note synthetic test, strict joint F1 improved from **42.82% to 89.74% raw**,
and **48.09% to 94.90% with unchanged CPU grounding**. Grounded exact-note
accuracy improved from 38.16% to 92.72%. Labels remain assistant-authored and
unreviewed; these are bounded synthetic results, not clinical accuracy or
equivalence to frontier models.

See the [review guide](REVIEW_GUIDE.md), the precommitted
[protocol](../../../../ADJ-LAYOUT-REPAIR-CURRICULUM-V2.md), and unchanged
[v1 evidence](../full-million-curriculum-v1/README.md).

## Diagnosis and targeted repair

The old chart/timing layout made the reader end its citation before timing
metadata, sometimes emitting that metadata as another observation. Pipe layouts
also lost exact spans and time binding. At threshold 0.0, both the earlier parent
and v1 missed full spans for all 954 chart/timing frames. Keeping 64 development
meanings fixed but canonicalizing their layout changed v1 F1 from 24% to 100%;
an unfamiliar metadata control scored 0%. See the [paired diagnostic](diagnostic/report.json).

Confidence contributed separately: v1's grounded hard-layout development F1
was 19.51% at its published threshold 0.7 and 23.03% at 0.0, still below the
earlier parent's 28.23% at 0.0. The [threshold sweep](threshold-diagnostic/report.json)
retains all twelve predictions. Lower confidence alone did not fix binding.

The curriculum adds **200,000 new TRAIN notes**, independently checked from
finished clause text, with field-order changes, internal separators, whole-clause
evidence and subject/time/state contrasts. All **100,000 prior target TRAIN notes
are retained byte-for-byte**. Original-million data, 58 concepts, 128-byte context,
architecture, decoder, CPU normalizer and medical rules are unchanged. Old
holdouts stay excluded; fresh dev/test bytes and semantic partitions were frozen
before gradients. Shared language components remain a limitation.

On the 1,009 exposed hard-layout development notes at **the same threshold 0.0**,
v1 raw F1 was 17.73% and grounded F1 23.03%; v2 reaches 100% for both, including
all 1,954 full-span frames. This is targeted exposed regression evidence, not
an independent holdout claim. The [matched-threshold analysis](validation/matched-threshold-regressions/report.json)
rescores saved predictions with zero model calls.

## Fresh test and remaining errors

Strict joint F1 requires the exact byte span and all semantic attributes to
match. Exact-note accuracy requires the complete prediction to match. Valid
byte citations alone do not establish that an interpretation is correct.

| Fresh synthetic stratum | Notes | v1 raw F1 | v2 raw F1 | v1 grounded F1 | v2 grounded F1 | v2 grounded exact notes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Seen repair layouts | 1,033 | 25.56% | 99.59% | 31.17% | 99.69% | 99.52% |
| Novel composed layouts | 1,659 | 13.67% | 84.80% | 15.84% | 88.84% | 83.79% |
| Fresh original grammar | 1,404 | 95.80% | 89.11% | 97.04% | 99.03% | 98.29% |
| All | 4,096 | 42.82% | 89.74% | 48.09% | 94.90% | 92.72% |

**Raw original-grammar accuracy regresses**, including value binding; unchanged
CPU terminology grounding repairs many errors. On the exposed old original test,
raw F1 falls from 96.99% to 92.75%, while grounded F1 rises from 97.56% to 99.43%.
Do not attribute full-system accuracy to the neural reader or claim all
regressions are resolved. Novel composed layouts remain the weakest fresh stratum.

The [ineligible step-20,000 development snapshot](diagnostic-step20000/report.json)
identified incomplete spans and duplicate metadata for
`Chart of … | finding | timing: …`. Its full 2,048 predictions and exact checkpoint
are retained. It did not change the frozen run; its development families differ
from final-test families. All [16 final prediction files](training/),
[training report](training/report.json), and [error analysis](validation/error-analysis.json)
retain failures and regressions. Exposed target development reaches 99.84% raw /
99.86% grounded F1 overall; exposed target test reaches 95.96% / 99.67%.

![Measured development and fresh test results](figures/results.png)

Export the [SVG](figures/results.svg) or [stratified CSV](figures/fresh-holdout.csv).
Earlier figure builds preserve legend-placement corrections; all three builds
have identical numerical CSVs. Presentation changes did not change any score.

## Cost, execution and replay

Warm start used the exact v1 reader with new AdamW. Selected and final are both
step 43,750: **1,000,000 unique originals plus 300,000 unique targets**, then the
fixed rehearsal tail, totaling 1,400,000 draws (1,050,000 original / 350,000 target).
Eligibility began at 40,625. [RUN_COMPLETE.json](RUN_COMPLETE.json) binds exposure.
Recorded trainer wall time was 16,655.54 seconds (4h 37m 35.54s), peak RSS
3,505,410,048 bytes (3.26 GiB). The full Bash worker took 4h 45m 40.66s including
preparation. Postworker resource logs include dependency waiting, not just work.

Weights occupy 944,596 bytes. The [NumPy CPU benchmark](validation/inference-benchmark.json)
measured p50 13.01 ms / p95 40.77 ms on eight repeated development notes,
240 timed calls plus eight warmups, peak process RSS 33,583,104 bytes. This
shared Linux-host measurement excludes native reasoning and is not a Mac
measurement or an isolated speedup comparison.

All ten fixed development observation projections matched. Eleven native case
epochs retain actual reader outputs, ADJ, CAS, CPU questions and replay; typed
follow-up and rule revision use zero new model calls. The [archive audit](validation/archive-validation.json)
records cold stdlib replay of three representative cases with no neural runtime.
The additional [cold inference check](validation/offline-inference/report.json)
creates a twelfth case with one real NumPy call and no JAX, then replays with
zero model calls and no neural runtime. Both phases ran under Linux socket
denial. This is observed offline behavior, not complete OS confinement.

## Reproduction and limits

The [training kit](training-kit.json) binds the 186,911,054-byte
`layout-repair-cpu-training-kit-v2.zip`: complete corpora, full prior targets,
separate parent/cache-authority readers, numeric optimizer checkpoints, licenses,
frozen runtime and executable commands. The reader/replay ZIP is 13,375,534 bytes,
bound by the archive audit. Neither bundles the exact pinned Linux binaries;
different builds require fresh case epochs. Use private extraction and `umask 077`.

[COLLECTION.json](COLLECTION.json) and [SUPPLEMENT.json](SUPPLEMENT.json) bind
their captured payloads; [INVENTORY.json](INVENTORY.json) binds all evidence except
itself. Executed producers and raw worker receipts remain unchanged. Initial
generation was externally killed before gradients; recovered closed shards
reproduced byte-for-byte. The successful detached pipeline has seven exit-zero
records. CPU tests include identical resumed model **and optimizer bytes**;
scoped coverage is 91%, with Ruff and scoped monkey-patch checks passing.

Numerical dependency admission still rejects the five package names; owner
[issue #22306](https://github.com/adhithyan15/coding-adventures/issues/22306)
remains unresolved. Local execution does not approve dependencies or make CI
green; the PR stays unmerged. Generated scoped capability interfaces and complete
transitive effect analysis remain gaps.

This is one combined data update and one seed. Finite synthetic syntax checking
is not clinical adjudication or unrestricted language understanding. Draft LRs
are uncalibrated and doses illustrative; supplied profiles and typed answers
are explicit inputs. Specialist review is required for clinical rules and
currency. Replay verifies the computation, not its medical premises.
