# Source-informed synthetic MYCIN language and CPU training

Expand the existing reader's language coverage within its 58-concept MYCIN
vocabulary and 128-byte context. Licensed sources inform wording/formatting;
assistant-authored intended frames remain unreviewed. Sources do not certify
invented patient findings or diagnostic rulebooks.

`basis/` retains MIT medspaCy context cues, Apache-2.0 Synthea text-export
formatting, and twelve previously approved CC BY PMC TRAIN reports. Snapshots,
authors/license evidence and 35 exact wording anchors are preserved. MIMIC's
credentialed DUA data and mixed-license full RxNorm releases are excluded.
MedMentions is surveyed as a possible CC0 annotation source, not ingested here.
See [the source survey](SOURCES.md). Retain `SYNTHEA_NOTICE.txt`, both upstream
license files and per-article attribution when redistributing the source bank
or complete corpus package; the full upstream project's extra components are
not included in this formatting-only snapshot.

The controlled renderer adds narrative/chart forms, alias case variants,
denial/uncertainty/question cues, explicit patient/family/time scope and paired
candidates changing one axis. It also rehearses old shorthand. Actual retained
contrast counts are reported; long clauses may not both fit. These are still
controlled templates, not unrestricted clinical language simulation.

From `code/specs/data/medical-shorthand`:

```sh
python -m source_synth.app /private/fresh-corpus --count 1000000 --eval-count 2048
JAX_PLATFORMS=cpu OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=4 \
  python -m source_synth.train /private/corpus /private/fresh-training \
  evidence/mycin-session-v1/reader --allow-assistant-synthetic \
  --steps 12000 --batch-size 32 --checkpoint-every 2000
```

Use the existing pinned `pointer/requirements-train.txt`. Generation/training
make no source/model downloads or external model calls. Compressed shards have
hash/count/byte bounds; SQLite checks global normalized-note uniqueness and
consistent split-isolated clause text. A sorted deduplicated meaning hash keeps
semantic-case derivatives in one split. Layout families are assigned beforehand.
Cue/vocabulary components are shared and warm-start exposure is recorded;
synthetic holdouts are not independent real-text clinical validation.

Only fresh private roots are written, with the manifest published last. An
interrupted corpus fails closed; generation resume is not implemented. Start a
fresh root rather than overwriting partial data. Temporary indices are removed.

Training regenerates every row, rechecks global uniqueness and builds a signed
int16 disk cache preserving -1 padding masks. A million rows need about 2.3 GB
for cache arrays; only minibatches enter the unchanged JAX model. Actual RSS,
time, draws and distinct examples seen are recorded. At batch 32, 12,000 updates
see 384,000 examples, not the whole million. Checkpoints contain inference
weights, not optimizer state; a warm start resets AdamW and is not exact resume.
Development selects checkpoint/threshold before final test scoring. Parent and
random baselines, raw/grounded scores and failed predictions remain separate.

The [completed CPU experiment](../evidence/source-million-v1/README.md) generated
the full million-note corpus and trained 12,000 updates in 85 minutes. Its
development-selected 233,875-parameter reader achieved 79.65% raw / 91.42%
CPU-grounded joint F1 on the synthetic test set, with 67.58% / 84.96% exact-note
accuracy. Those are bounded synthetic results, not clinical accuracy.

Explicitly install the expanded catalog with a completed reader:

```sh
python -m mycin_session.app --cli /path/to/adj-lang-cli --verify /path/to/adj-verify \
  create note.txt /private/fresh-session /private/training/student ../mycin-2026 \
  --catalog source_synth/catalog.json
python -m unittest source_synth.test_source source_synth.test_training
```

The catalog/table become CAS assets before inference; notes, raw predictions,
normalization and native programs retain exact source bytes. Older sessions use
their frozen runtime. Clinical rules remain unconfirmed, LR scores uncalibrated
and dose feasibility illustrative. Synthetic volume does not prove medical
accuracy or frontier equivalence.

`render.py` takes injected source reads and deterministic seeds. `app.py` and
`train.py` assemble selected filesystem/SQLite/numeric adapters. See
`required_capabilities.json`; generated scoped interfaces and complete
native/transitive effect analysis remain gaps. Private roots, hashes and
read-only memory maps are not complete OS confinement or source authentication.
Corpus loading binds to the independently installed source bank/catalog, not
only a caller-provided manifest.

## Optional clause-local inference

Add `--reader-mode clause_refine` to a new MYCIN consultation to reread each
predicted clause using the same captured model. The first pass, candidates and
exact input spans are retained. One full-slice candidate may supply attributes,
including polarity; original quotes and frame count stay fixed. CPU replay
reconstructs this transformation without loading a neural runtime. Forward-pass
counts increase explicitly; typed answers/reasoning/replay still use zero new
passes. Global context outside a slice can be lost, so separate real-text
assessment is needed; this research method is optional and not the default.

On the fixed first 128 development notes at the 2,000-step checkpoint, this
pilot improved raw F1 from 72.49% to 79.04% and grounded F1 from 75.34% to 81.17%.
These are development observations. Primary training/selection/test reporting
remains single-pass; optional-method final results are kept separate. Run
`python -m unittest source_synth.test_refine` for its byte/trace invariants.

The final separate synthetic test scored 80.65% raw / 92.56% grounded F1 with
5,620 passes for 2,048 notes. Rereading fixed 64 previously incorrect grounded
notes but regressed 30 exact ones. It therefore remains explicitly optional;
see the retained predictions and error analysis before using it.
