# Changelog -- ADJ105 chest-pain head-to-head

## Training set phase 1b: security review fixes (2026-12-16)

* HIGH -- `verify_dataset.scan_template_record` trusted a record's own edit log: one logged "typo"
  whose `before` was a whole sentence let arbitrary prose replace a mined sentence and still pass.
  Each edit must now be one `noise.py` can make (`noise.edit_problem`: a single swap / drop / double /
  keyboard-neighbour slip in one `[A-Za-z]{5,}` word, never the first letter; a bank abbreviation
  for its own full form, not glued to a letter or hyphen; a dropped final full stop; ", " made " "),
  with exactly the fields op/at/before/after, string fields, at most 5 edits per unit.  Fact spans of
  edited units must equal the bank spans carried through the edits.
* MEDIUM -- the attribution scan ran only for tier "template" or ids `synth-t-*`.  It now fails
  closed: a tier other than "template" / "real" fails, and every non-real record is scanned.
  `assemble.py` rejects excluded and unknown tiers and runs the same bank scan (`--bank-dir`).
* LOW -- a unit's labels could be dropped silently: every fact of the unit's bank entry must be
  labelled exactly once with the bank's predicate and polarity, the unit's kind must be the bank
  row's kind, and headers, traps and distractors carry no label.
* LOW -- the article licence was found by a lazy regex over raw XML (quadratic on many unclosed
  `<license` tags); it is now read from the parsed tree.
* LOW -- the proper-noun test skipped the first word; it now covers it (a first word passes if >= 5
  documents use it in lower case or open a sentence with it), and calendar dates ("March 3") are
  refused.
* INFO -- XML parse errors skip and count the document; pool records must carry `xml_sha256` and
  `canonical_text_sha256`; `verify_canonical` uses the miner's `xml_reject_reason`; the licence
  NC/ND check accepts Unicode hyphens.
* Tests: the review's proofs of concept (forged edit, tier flip, dropped label) and controls for each
  fix are in `test_phrasebank.py`.
* Re-mined: 753 fact sentences (was 757), 186 distractors (was 187); the first-word rule removed
  4 fact sentences and 1 distractor ("Waxing pain ...", "Medics provided ...", "Decannulation ...",
  "Concomitantly, ...", "Thromboelastography ...").  Template tier regenerated: 3,000 records,
  15,021 facts, `data/templates.jsonl.gz` sha256 `d8343e4c...`.  `data/para.jsonl` (excluded tier) now
  fails `verify_dataset.py` by design.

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
