# Full million plus 100,000 targeted notes: completed CPU experiment

The run completed **37,500 updates on CPU** in **4 h 00 m 11.038 s**, covering
every original million training note and every one of 100,000 new targeted notes.
The selected reader remains **233,875 parameters**, with **944,596 bytes** of
weights. This is a bounded MYCIN research extractor: **58 concepts, 128 UTF-8
bytes per event**, assistant-authored synthetic labels and unconfirmed medical
rulebooks. It is not a general medical model or a clinical accuracy study.

## Fresh synthetic results and a substantial remaining failure

The new test contains 2,048 notes and 3,659 intended frames. Strict joint F1
requires the exact source span and every frame attribute to match. Exact-note
accuracy requires the entire intended frame set. CPU grounding uses the existing
terminology normalizer on actual predictions; it is reported separately.

| Fresh test endpoint | Published parent | Full-coverage reader |
|---|---:|---:|
| Raw reader joint F1 | 59.44% | 93.95% |
| Raw exact-note accuracy | 43.55% | 82.76% |
| CPU-grounded joint F1 | 73.81% | 94.61% |
| CPU-grounded exact-note accuracy | 58.40% | 83.54% |

Grounded precision is 3,308/3,334 (99.22%) and recall is 3,308/3,659 (90.41%).
The fresh original-grammar stratum has 909 notes/1,456 frames: grounded F1
96.94%, exact-note accuracy 91.75%. The targeted stratum has 1,139 notes/2,203
frames: grounded F1 93.02%, exact-note accuracy 77.00%. All notes have structurally
valid returned byte citations; that does not establish correct interpretation.

**Different held-out layouts remain a major weakness, including regressions.**
The development set uses different fixed target layout families from the test.
The selected reader's raw development F1 is only 52.95%. A post-selection
diagnostic, without changing model, threshold or method, reproduces that score
and measures both development strata:

| Development CPU-grounded endpoint | Parent | New reader |
|---|---:|---:|
| Overall F1 (2,048 notes) | 57.83% | 57.39% |
| Original-grammar F1 (1,039 notes) | 94.70% | 98.69% |
| Targeted-layout F1 (1,009 notes) | 28.23% | 19.51% |
| Targeted-layout exact-note accuracy | 8.13% | 4.06% |

For example, `Chart of {subject}: {phrase}; timing: {time}` and
`{subject} | time={time} | {phrase}` expose segmentation and scope/time failures.
The reader can cite timing metadata as a finding or miss a qualifier. Alias
grounding rejects unsupported phrases but cannot recover missing meaning.
The much stronger test formats must not be treated as evidence of universal
formatting robustness. [Issue #22309](https://github.com/adhithyan15/coding-adventures/issues/22309)
tracks this remaining work; future releases need new evaluation families.

The exposed old test is secondary regression data: grounded F1 91.42% → 97.56%,
exact-note accuracy 84.96% → 92.97%. Recomputed parent metrics match its published
report, apart from elapsed time. This old test did not select the checkpoint.

![Development curve and fresh synthetic results](figures/results.png)

The [SVG](figures/results.svg) and underlying [development](figures/development.csv)
and [test](figures/fresh-holdout.csv) tables retain the plotted values. The
development/test discrepancy above is essential context for this figure.

## What was actually trained

The published step-12,000 parent was warm-started with **new AdamW state**.
This is distinct from exact optimizer continuation. A seeded permutation first
covers all 1,100,000 notes, then a balanced 100,000-draw rehearsal tail follows.
Questions, uncertainty, denial versus observed negative results, subject/time
switches, repeated concepts and multi-clause notes receive targeted examples.
No reference interpretation substitutes for model inference.

The final run consumed 1,050,000 original draws and 150,000 target draws, with
1,000,000 and 100,000 unique notes respectively. Development selected update
34,375 at threshold 0.7, after exactly one complete pass over both sets. Only
checkpoints with complete coverage were eligible. The selected snapshot has
1,100,000 draws; the final run has 1,200,000. The parent's published threshold
remains 0.0. There was no post-test tuning of this release.

Peak reported training RSS was **3,052,527,616 bytes** (2.84 GiB). Reported loop,
development and final-evaluation time is 14,083.038 s; the Bash wall measurement
also includes initial preparation. Linux NumPy inference over eight repeated
development notes (240 calls) measured **12.17 ms p50 / 14.46 ms p95**, with
33,193,984 bytes peak RSS. This shared-host warm-reader measurement excludes
native ADJ reasoning and is not a Mac benchmark or a controlled speedup study.

Licensed medspaCy cues, Synthea formatting and twelve previously exposed CC BY
TRAIN reports inform invented notes. Intended labels are unreviewed. Global
normalized note/clause audits span original and new splits, but shared language
components remain. Limited plausibility checks apply to new targets only; the
original million retains known awkward combinations. This single-seed combined
experiment cannot isolate full-coverage and targeted-data effects. It supplies
no independently adjudicated real-text or frontier-model comparison.

## CPU reasoning, correction and replay

Eight previously used controls match expected active-observation projections;
these checks do not establish full-parse accuracy. Seven actual-model native
cases retain source, raw/grounded frames, ADJ programs, results, follow-up
questions and citation verification. Typed follow-up and a rulebook revision
each take **zero new model calls**. Supplied typed answers and research profiles
are explicit demonstration inputs, not facts inferred from the original note.

Fresh private archive extraction verifies all 82 frozen runtime files and
stdlib-only native replay with **zero model calls and no loaded neural runtime**.
A separate fresh socket-denied process also creates a new consultation using
the actual selected NumPy reader (one model call, no JAX), then replays it in a
stdlib-only process. This demonstrates the observed offline path, not complete
OS confinement. Native binary hashes are pinned in each case; other builds need
new case epochs. Generated scoped interfaces and full transitive host-effect
analysis remain gaps. Replay proves the saved computation, not medical truth.
Clinical likelihood ratios are uncalibrated and drug doses illustrative.

## Evidence and reproduction

- [RUN_COMPLETE.json](RUN_COMPLETE.json): completion, coverage and reader/archive
  identities. `RUN.json` intentionally preserves the historical launch stage.
- [training/report.json](training/report.json): selection, resource record and
  all eight raw/grounded test prediction files alongside it.
- [validation/development-audit.json](validation/development-audit.json),
  [failures](validation/development-first-twenty-grounded-failures.json) and
  `development/*.json.gz`: every new/parent development prediction, with
  compressed and decoded hashes in [development-payloads.json](validation/development-payloads.json).
  The parent diagnostic rescores saved parent predictions rather than claiming
  an additional parent forward pass.
- [validation/error-analysis.json](validation/error-analysis.json): independently
  recomputed test counts, attribute mismatches and first twenty grounded failures.
- [validation/native-summary.json](validation/native-summary.json),
  [archive-validation.json](validation/archive-validation.json) and
  [offline-inference.json](validation/offline-inference.json): actual native and
  cold offline results. `native/` retains ten complete case directories.
- [reader/](reader/), `frozen-runtime/`, `producers/`, `logs/` and
  [INVENTORY.json](INVENTORY.json): exact assets and published file identities.
- [REVIEW_GUIDE.md](REVIEW_GUIDE.md): extraction and clinical review entry points.

Selected manifest SHA-256:
`c223e21983f67303025235fa15f3c3f3d47751769a6f2c2bb8fc7284a022491d`.
Weights SHA-256:
`41519f002c26c7878f4944d4090d7d753b6da8a01d2e1e9b0aa59b16a1601908`.

The local `full-million-cpu-training-kit-v1.zip` is 159,507,939 bytes, SHA-256
`c7f325d5b8dc233d20fd7585ca691bb10b27a5b523cf54c193a32384a184d36a`.
It includes both full corpora, licenses, exact parent/selected readers, all new
checkpoints/optimizer state, predictions, frozen runtime and a README with
reproduction/resume commands. The large encoded cache is rebuilt with its
included zero-model helper and must reproduce all nine signed cache hashes.
The separate reader/replay ZIP is 11,271,485 bytes, SHA-256
`eed3079935f73476b84b02e536579bd65c751899e59edd7b6908fa2990605bb9`.
These archives are local artifacts, not claimed to be hosted GitHub downloads.
Use `umask 077` and fresh private directories for extraction and replay.
Exact optimizer resume binds the captured numerical runtime; portability across
CPU architectures or macOS does not imply identical training bytes.

Local numerical tests, resume equivalence, native execution and archive checks
passed. Hosted numerical qualification is **blocked by dependency admission**,
not green. [CI_DEPENDENCIES.md](CI_DEPENDENCIES.md) and
[issue #22306](https://github.com/adhithyan15/coding-adventures/issues/22306)
provide the concrete owner review packet. Existing gates and numerical test
commands remain intact. The PR remains open and unmerged.
