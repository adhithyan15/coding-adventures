# Source-informed synthetic MYCIN data and CPU adaptation

The user authorizes public-source research, diverse synthetic generation and
CPU training here, including runs taking hours. Retain the bounded MYCIN scope
before adding specialties. Generate one million training notes plus separate
held-out synthetic notes; do not describe them as independently adjudicated
medical cases. Preserve the current reader, frozen datasets and replay epochs.

## Sources and meaning

Inspect primary availability/license evidence for medspaCy context cues, Synthea
export formatting, article-specific PMC case reports, MedMentions, RxNorm and
MIMIC. Retain download URLs, raw response hashes, attribution/license evidence
and explicit inclusion/exclusion reasons. No credentialed MIMIC download or
wholesale restricted terminology import. No external model calls.

Use permissively licensed context/format sources and the previously approved
PMC TRAIN articles as language/style bases. Archive exact source snapshots and
byte anchors. A source basis is not a claim that a fabricated patient exists or
that its findings are medically verified. Assistant-authored intended frames
remain explicitly unreviewed. Do not use the legacy article validation/test
partitions. Do not weaken the human-reviewed real-text export gate.

Keep the existing MYCIN finding bindings and 128-byte inference context. Expand
controlled grammatical forms, section styles, abbreviations/case, narrative,
patient-reported speech, subject/time scope, denial, possible findings and
explicit questions. Include contrastive cases and legacy-style rehearsal. Every
frame must round-trip to original UTF-8 bytes; never silently truncate notes.
Frozen family/semantic-composition assignments precede generation. Preserve
unknown/conflicting observations rather than authoring hidden clinical defaults.

## Scale and training

Add an isolated source_synth application beside the existing pipelines. Pure
rendering and source selection accept injected bytes; explicit host boundaries
handle sources, shards, SQLite uniqueness indices, numerical cache and training.
No source or model downloads during generation/training/replay. Declare host
capabilities and generation/confinement gaps.

Generate bounded compressed JSONL shards with full hashes/counts and a sealed
manifest. Check duplicate normalized notes, conflicting/cross-split clause
text, semantic-composition split, intended meaning, provenance and byte spans.
Use on-disk indices and bounded iterators instead of collecting the corpus in
RAM. Completed shard records are immutable; interrupted unpublished outputs
must fail closed or resume only after full validation, never be silently trusted.

Training reads audited shards, uses a bounded disk-backed encoded cache and
fixed CPU minibatches. Keep the existing numeric architecture, checkpoint format
and decoder. Warm-start from the exact installed baseline; record weights,
corpus/code/config identities, seeds, actual examples seen and optimizer reset.
Use development-only checkpoint/threshold selection, save failures, and score
test only after selection. Retain random/current-reader baselines, raw neural
and CPU-grounded metrics, and fixed development controls. Warm-start exposure
means new synthetic splits are not a clean clinical blind study.

Run a materially longer CPU adaptation with measured progress/checkpoints and
no claim that every million-case corpus member was seen unless measured. Never
publish a future final accuracy from an in-progress run. A new reader/casefold
catalog must be explicitly installed/bound into MYCIN CAS before actual inference;
typed follow-up and native replay remain model-free.

## Verification and publication

Test source authority/licensing/split exclusion, deterministic rendering,
contrastive scope/negation, exact Unicode spans, uniqueness, interrupted output,
shard/hash drift, bounded cache, actual gradients/checkpoints, held-out isolation
and cold native integration. Run appropriate regressions/lint/policy checks and
mandatory security review before pushing. Publish source survey, actual corpus
audit, training/evaluation artifacts and reproducible commands through the
existing open research PR without merging. Clinical review/frontier comparison
remain prospective; source variety and synthetic volume alone do not prove them.
