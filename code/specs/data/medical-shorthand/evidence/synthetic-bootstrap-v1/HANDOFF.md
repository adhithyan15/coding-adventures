# Working synthetic reader bootstrap

This packet contains actual training results and runnable artifacts, not a
request for physician labeling. The assistant authored the synthetic inputs
and intended interpretations in this Codex conversation. No physician labels
were used. Gradient training and deployed inference use local CPU without a
remote inference endpoint; this is not a claim of offline assistant authoring.

## What now works

- 100,000 distinct synthetic training notes, plus 256 dev and 256 original test
  notes, with exact UTF-8 byte targets and retained source/family ancestry.
- A **228,152-parameter** byte reader. Its unquantized numeric weights occupy
  **921,704 bytes**. Training ran on local CPU; the measured continuation process
  peaked at about **2.5 GB RAM**. The user's Mac has not been measured.
- A separate CPU alias table grounds canonical entity IDs inside model-selected
  spans. It preserves assertion type, negation, uncertainty, subject, time and
  spans; unknown/ambiguous identities remain uncovered. Raw neural outputs and
  every CPU change are retained. This is a hybrid pipeline, not a claim that
  the neural model learned all corrected IDs.
- Native ADJ evaluates installed candidate rulebooks, verifies source citations
  and derivations, and replays saved decisions without model inference.

The original example now runs through actual compact inference and CPU reasoning:

`adult; on MTX qwk; Bactrim?`

The accepted interpretation is an adult patient, current methotrexate use and a
question about TMP/SMX. Weekly wording remains in the evidence quote; there is
no separate learned frequency field. The CPU derives a **hypothetical medication
review flag**, not a prescription or established TMP/SMX use. Inspect the
[actual interpretation](diagnostics/native/original_known_demo/interpretation.json),
[raw neural output](diagnostics/diagnostics-demo-raw.json),
[executed explanation](diagnostics/native/original_known_demo/explanation.txt)
and [verified result](diagnostics/native/original_known_demo/verification.json).

All six fixed **development** checks pass with the selected hybrid demonstrator:

| MTX input variant | CPU result |
|---|---|
| Current use, including the original weekly shorthand | Hypothetical TMP/SMX–MTX review flag |
| Explicitly denied use | This flag is not established |
| Mother's use | This flag is not established for the patient |
| Historical use | This flag is not established by current-use rules |
| Uncertain use | Clarification required; this flag is not established |

There are two positive notes and four qualified variants. No flag is a conclusion
of overall safety. These controls are assistant-authored engineering checks,
not independent clinical validation. Full [six-case results](diagnostics/native/summary.json)
and four fixed first-held-out [native cases](native/summary.json) are included.

## Checkpoint and evaluation disclosures

The original dev-F1 winner was update step 1500. It performed poorly on the plain
development controls. The demonstrator instead requires all six hybrid controls
to pass, then selects the highest recorded dev F1 among passing checkpoints.
That selects step 2000. This choice happened after the earlier general evaluation;
it is not presented as a prospectively preselected clinical model. The complete
[four-candidate matrix](diagnostics/demo-checkpoint-selection.json) is retained.

| Reader and synthetic evaluation | Raw strict F1 | CPU-grounded strict F1 | Grounded whole-note exact |
|---|---:|---:|---:|
| General dev winner; original 256-note test | 62.69% | Not measured here | Not measured here |
| General dev winner; prospective 512 notes | 76.90% | 80.23% | 61.33% |
| Selected demonstrator; same prospective 512 notes | 76.86% | **79.58%** | **59.38%** |

The original raw test was observed before CPU normalization was implemented.
The [prospective set](prospective/prospective-freeze.json) was frozen beforehand:
512 notes from four new realization families, no exact training/dev note or
clause collisions, but shared known aliases and phrase components. Both candidate
evaluations are published. The second reader was chosen by development controls,
not by comparing these prospective scores. None of these sets is independently
adjudicated clinical text or evidence of frontier-level performance.

Strict F1 requires exact spans and all seven meaning fields. Whole-note accuracy
is substantially lower: **this is a working training baseline with remaining
generalization errors**. The original untrained baseline scored zero strict F1.
All predictions, failures and tradeoffs are retained in [RESULTS.json](RESULTS.json).

## Run locally

Use the PR checkout and the pinned `pointer/requirements-train.txt` dependencies.
From `code/specs/data/medical-shorthand`, set `PACKET` to this directory and run:

```sh
python -m synthetic_reader.app extract "$PACKET/demo-reader" /private/note.txt /private/extraction \
  --alias-catalog "$PACKET/corpus/catalog.json"
```

The optional CPU table and raw completion are saved with the accepted output.
Inference uses NumPy; JAX and the original large teacher are not needed.
See the [implementation commands](../../synthetic_reader/README.md) for generation,
training, local checkpoint updates and full native demonstration. All output
roots must be fresh. Full training JSONL bodies are in the downloadable training
kit; this repository packet includes their exact manifest/hash and the first
64 training rows, plus complete dev/test/prospective files.

**Since 2026-12-25** the bundles in the current tree are not the recorded ones:
the ADJ trust codemod rewrote their programs, so the recorded software rejects
them. Replay the bundles as committed at
`12e4d47fa08c6a3c127c04b5148aedda106c444f` (`git archive` that commit's
`code/specs/data/medical-shorthand/evidence` into a private directory).

Archived native records pin the exact Linux binaries used. To replay them use
those binaries and the recorded compiler epoch:

```sh
python -m pointer.cli replay "$PACKET/native/cas" \
  "$PACKET/diagnostics/native/original_known_demo" --cli /path/to/pinned/adj-lang-cli \
  --verify /path/to/pinned/adj-verify
```

On another platform, build that platform's engine and create new cases; do not
edit old binary pins. Mac performance and resource-supervisor behavior remain
unmeasured. Archived generic replay checks saved final interpretation→ADJ.
The demo/diagnostic driver separately recomputes alias grounding from raw
completion/table/report CAS objects. The whole final demonstration was run with
Linux socket creation denied; cold ADJ replay imported no neural runtime.

## Reproduction, review and limits

The code epoch is recorded in [AUTHOR.json](AUTHOR.json). Exact source snapshots,
parent weights, all intermediate checkpoints, early interrupted-run logs and
failed diagnostics remain available. The first training attempt was interrupted
to fix source-version binding. The second was stopped after its 2000-step
checkpoint because plain-note checks failed despite good template dev scores.
Train-only refinement preserved original dev/test bytes. Continuation used a
fresh optimizer, not an exact interrupted-run resume.

Twenty new full tests pass, including actual gradient updates and native replay;
production-code coverage is 91%. The lightweight gate has 123 passing checks;
all 63 existing pointer regressions pass. Scoped policy/capability checks pass.
The inherited repository-wide policy findings are not claimed clean. Earlier
full native runs remain local; their summaries and record/output hashes are
published, alongside full corrected final cases.

The reader currently has 128-byte context, a closed 33-entry concept catalog and
nonoverlapping frames. It lacks separate numeric/frequency/conditional targets.
Alias meanings and twelve medical review rules remain unconfirmed drafts. No
doctor review, real clinical accuracy study or frontier comparison is complete.
General goal-directed CPU follow-up planning remains future work. Physician
involvement can follow this technical demonstration; it was not a prerequisite
for generating the data or starting training. For later rule confirmation, the
[existing twelve review cards](../model-knowledge-v1/HANDOFF.md) are ready.
