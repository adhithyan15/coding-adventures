# Changelog -- ADJ105 chest-pain head-to-head

## Training set phase 1b: mined phrase banks replace the hand-written templates (2026-12-16)

Driven by the repo owner's rule: every natural-language sentence or phrase in a training set comes
from licensed real text, a permissive open-weights model run locally (Qwen3-8B, Phi-4-mini), or the
owner.  Claude may write code, not training text; the only hand-written glue is whitespace, newline,
full stop, a/an agreement and capitalisation.  The phase-1 template tier broke the rule.

* Removed: the ~230 Claude-written phrasings in `training/templates.py` (`PRESENT`, `NEGATED`,
  `UNMAPPED_*`, `FILLER`, `ITEM_PMH`) and the openers and layout headings in `synth.py`
  ("TRIAGE NOTE (RN):", "CC: chest pain", ...).  `templates.py` now holds only the glue list.
  The 312 retired strings are kept as a test fixture (`test_fixtures/retired_phase1_phrasings.json`,
  marked not-training-data) so a test can prove they are gone.
* New `training/phrasebank/`: `mine.py` (deterministic miner over the phase-0 training pool XML,
  untrusted-input guards, per-article and per-pool CC BY / CC BY-SA gate, benchmark / post-cutoff /
  real-tier exclusions, refusal log), `cues.py` (classifier A: regex cue grammar with spans),
  `concepts.py` (classifier B: tokens + NegEx window), `make_exclusions.py` + `exclusions.json`,
  `bank.py`, `textutil.py`.  Banks in `training/data/phrasebank/`: 757 fact sentences, 4 traps,
  187 distractors, 8 headings, 230 abbreviations from 308 reports; every row carries PMCID, DOI,
  licence, canonical-text sha256, byte span and sentence sha256.
* `synth.py` rewritten (generator `adj105-synth-v3`): the archetype sampler is kept; records are
  realised from whole mined sentences only (no slots), with `render.py` (units and pieces; spans
  derived; edits logged and replayable) and new `noise.py` (typos, mined abbreviations, punctuation,
  mined distractors and traps, reordering, labelled duplicates).  Cells with < 3 mined sentences are
  not generated (`--min-bank`); each sentence is used at most 40 times.
* Template tier regenerated: 3,000 records, 15,000 facts, committed as `data/templates.jsonl.gz`
  (sha256 `f2a9e26c...`; uncompressed `b833b17f...`; gzip header has no time or file name).
* `verify_dataset.py`: every byte of a template record must be attributed to a bank unit or to listed
  glue; edits must replay; each fact must equal its bank label; gzip input; `--bank-dir`.
* `assemble.py`: the paraphrase tier is excluded (its prompt quoted the retired Claude wording and its
  quotes copy it); `dataset_version` `adj105-train-v2`; manifest records bank and template hashes.
* Tests: new `test_phrasebank.py` (provenance, licences, exclusions, both classifiers on every bank row,
  byte attribution, retired-phrasing scan, negative controls for every check, optional re-mining);
  `test_synth.py` rewritten (labels re-derived from sentence text, determinism, byte-exact regeneration).
* Known losses: no mined coverage for positional pain, `pending`, and most negated vitals / ECG /
  quality cells; prior MI, family history (present), sharp, pleuritic, both-arm radiation and serial
  undetectable troponin are thin and not generated.  Details in `training/DATASET.md`.
