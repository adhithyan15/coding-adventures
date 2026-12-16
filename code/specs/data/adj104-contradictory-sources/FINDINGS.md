# ADJ104: contradictory sources: extract, don't resolve (surface vs silently resolve; correction loop; closed-output extractor)

**Status.** Synthetic data, **one seed (seed 0)**, tiny char-level transformers (0.12 to 0.14 M
parameters), CPU only. Every number is in `results/*.json`; `python summarize.py results/` prints
all tables. "Measured" means it is in those files; statements marked *inference* are not measured.
This builds on ADJ103 (record format, verifier, pointer model, conventions) and is evidence for
ADJ-CPU-FIRST sections 5 (extract, don't resolve) and 11 (corrections).

## 0. Criteria first: defensible, auditable, locally correctable

What the owner asked for is not the right answer (sometimes there is none) but work that is
defensible, auditable and cheap to correct. Headline, each point backed by a table below.

1. **Defensible.** Arm X (extract, then CPU rulebook) lists every claim with its byte span, source
   tag, polarity and the policy digest, and abstains with a *typed* reason (`conflict_unresolved`,
   `value_negated`, `no_claim`). All 179 wrong ungated X answers have the offending sentence listed in
   the record (179/179). The silent-resolve arm S cannot show the dispute (0/277 wrong answers list
   competing claims). With the verifier's symbolic gate, X produced **0 wrong answers in 1,900
   queries**, at the cost of coverage (46.5% answered-correct vs 59.2% ungated). The gate rests on a
   hand-written reader that knows the templates, so this is an in-distribution result, not a guarantee.
2. **Auditable.** Records replay bit-for-bit in two fresh processes (300 queries, X/G/S1 digests
   equal). The verifier rejects all 37 tampered-record controls (including a dropped conflicting
   claim and a policy-digest mismatch) and accepts the untampered and validly-signed ones (section 5).
3. **Locally correctable.** A signed claim override (extractor mistake) or precedence override
   (resolution dispute) fixed **24/24** disputes, changed exactly one output each, the changed set was
   predicted exactly from stored claims in 12/12 (class E) and was inside the predicted slot set in
   12/12 (class R), with 0 correct-to-wrong. Fine-tuning the same disputes changed 96 to 554 of 660
   outputs per fix and flipped 64 to 152 correct outputs to wrong **every time**; the full-corpus replay
   diff detected all of that (0 of 48 fine-tunes were shippable under a "no correct-to-wrong" rule).
   Overrides do **not** transfer to paraphrases (by design: they are keyed on the input hash).

**Hypothesis check.** The owner's claim "after extraction, the inference should move to CPUs" is
supported on these measures (policy changes, typed abstention, local correction). "Extraction
contains reasoning that we can audit and fix" is only partly supported: the extractor's errors were
visible and locally fixable (override), but the extractor was **not accurate** (86.4% label accuracy
per sentence; 41% on held-out templates) and its dominant error is a role confusion (section 3),
so the gate, not the model, carried the defensibility. Where a result goes against the hypothesis
it is stated plainly (sections 2, 3, 6).

## 1. Setup (what was built)

**World** (`adj104_core.py`). Slot = `parent_of_record(Name)`, single-valued, so two different values
are a genuine conflict. Sentences carry a source tag (registry tier 3, diary 2, plain 1, "Rumor has it
that" 0), an optional `Correction:` marker, and polarity (positive, or negative "A is not B's
mother"). Conditions: agree1, agree2 (paraphrase agreement, same parent, two templates: not a
conflict), conf_tier, conf_tie, correction (including a rumor "correction" against a registry
claim), near_name (parents differing by one character, e.g. "Roba"/"Roda"), negation (a negation of the
asserted value), neg_other (negation of a *different* value: no conflict), three_way, absent
(only unrelated or unmapped sentences), plus eval-only `ood_tmpl` (two held-out templates) and
`ood_tag` (an unseen source phrase "Per the ledger,", true tier = plain). Half the documents carry a
second slot with its own conflict, and decoys include the queried name as a *parent* of someone else.

**Reference decision.** Policies are data with a SHA-256 digest: `P1_reliability` (higher tier wins; a
correction beats a non-correction at equal tier; remaining ties, or a negation tying an assertion,
give `conflict_unresolved`; a negation retracts a value only if it outranks every claim asserting it),
`P2_latest` (latest claim wins), `P3_strict` (any disagreement abstains). "Correct" means "equals the
policy applied to the TRUE claims". Gold P1 mix over the 1,900 queries: 1,323 answer, 351
`conflict_unresolved`, 150 `no_claim`, 76 `value_negated`. **Circularity to keep in mind:** the
rulebook is the reference, so rulebook-on-true-claims is 100% by definition; X is measured only on how
well it extracts, and S on how well it learned the policy in its weights.

**Arms** (all AdamW, same hyperparameters as ADJ103, deterministic XLA flags):
- **X** (131,841 params, 7,000 steps, bs 64). A deterministic prefilter (regex: sentence mentions the
  name) selects candidates; X sees ONE sentence plus `?|Name|` and emits `REL (POL SRC CORR NAME+)? EOS`:
  labels from closed sets (`parent/none/unmapped`, `pos/neg`, `registry/diary/plain/rumor`, `corr/base`)
  or **pointer copies** of alphabetic characters of that sentence. Decoding is grammar-constrained.
  The record lists every segment of the document (prefilter skip or model extraction), then all
  claims, then the rulebook decision.
- **S1 / S2** (142,081 params, 5,000 steps, bs 32). Silent resolve: the candidate sentences in, one
  answer (pointer copy) or `none` out, trained on the P1 / P2 reference answers.
- **G** (121,344 params, 9,000 steps, bs 64). A plain causal char LM with no pointer head producing
  the same structured text (`parent|pos|registry|base|Roba.`) free-form. G has 8% fewer parameters
  than X because it has no pointer head (not equalised).
- **Rulebook.** Python (`adj104_core.resolve`, the reference) and a real ADJ rulebook run by
  `adj-lang-cli` for positive-claim documents (section 7).

**Record and verifier** (`pipeline104.py`, `verify104.py`, schema `adj104.record/1`). The verifier reuses
ADJ103's `Res`, bounds constants and exit convention and keeps every ADJ103 check (weights/code/record
hash, input hash, evidence bytes, replay bit-for-bit, copy fidelity with `doc_byte` recomputed,
admissible pointer, support, necessity, counterfactual, bounds, `x.malformed` never a traceback; early
exit on structural failure). Added: `m.coverage` (the entries tile the document segmentation, prefilter
flags recomputed), `m.omitted_claim` (the independent reader finds a claim the extractor labelled
none/unmapped, i.e. a dropped claim), `m.claims` (claim list and digest must equal what the entries
derive), `n.resolution` (rulebook re-run on the listed claims), `a.policy` (spec and digest must equal
the reviewed table), `g.grammar` (closed vocabulary; out-of-vocabulary label fails), `y.attr` (claim
attributes must equal the reader's: source-tag escalation fails), signed claim and precedence
overrides (HMAC, public demo keys, `WARN a.demo_keys`: mechanism only, not authorship).
Arm S records get d/r/c/p, plus `n.cpu_resolution` and a standing `WARN m.no_claim_listing`.
**Arm G has no record**: it has no provenance for copies, so it is scored only through the same
sentence-level reader gate.

## 2. Q1: surface the conflict vs silently resolve

All 1,900 queries (reference = P1 on true claims). Wrong = answered and the reference differs (or
abstains).

| arm | correct | WRONG | abstained |
|---|---|---|---|
| X + CPU rulebook, ungated | 1124 (59.2%) | **179** (9.4%) | 597 (502 right, 95 missed) |
| X + rulebook, gated by verifier's symbolic checks | 883 (46.5%) | **0** | 1017 (577 right, 440 missed) |
| S1 silent resolve, ungated | 937 (49.3%) | **277** (14.6%) | 686 (443 right, 243 missed) |
| S1 gated by the CPU rulebook check | 930 (48.9%) | **7** (0.4%) | 963 (574 right, 389 missed) |
| G + rulebook, ungated | 660 (34.7%) | **640** (33.7%) | 600 (413 right, 187 missed) |
| G + the same symbolic gate | 360 (18.9%) | **0** | 1540 |

- X abstentions are *typed*: of 502 right abstentions the reason also matched in 479. S1 has only
  `none`.
- **Per-condition** (`summarize.py`): X is essentially perfect on conf_tier (196/200 correct, 0
  wrong) and ties (138/150 abstain, 12 wrong), 193/200 on corrections, but 14 wrong on negation and
  **39 wrong on ood_tag, 54 wrong on ood_tmpl**. S1 is worse on corrections (21 wrong), three_way
  (27), negation (34) and is wrong on 13 of 150 agree1 (single-claim) documents.
- **Where X goes wrong** (sample of 15% of the eval set, 5,391 candidate sentences total in the
  full run; `error_breakdown.py`): 61 of 122 sentences in which the queried name is the *parent* of
  someone else were labelled as claims about the name (role confusion); 27 real claims were labelled
  `unmapped` (mostly unseen templates/tags), 24 real claims got a wrong relation. Overall strict label
  accuracy 86.4% (ood_tmpl 41%, ood_tag 64%, everything else 79 to 96%). I did not tune or enlarge
  the extractor; more training or data would likely help but that is *inference*.
- **Traceability of wrong answers** (measured):

| | wrong answers | disputed premise visible in the record | caught by the CPU gate |
|---|---:|---|---:|
| X + rulebook | 179 | all 179: the bad sentence's entry (bytes, token trace, label) is in the record; claim list, tags, winner and `disputed` flag listed (flag set on 80 of them) | 179 |
| S1 silent | 277 | competing claims listed: **0/277** (187 of these were on documents that contain a real conflict) | 270 (7 slip through: the reader cannot parse unseen-tag sentences, so the CPU resolution agrees with S1's wrong answer) |

  Caveat: S1's CPU gate re-extracts and re-resolves with the reader and rulebook, i.e. it *is* arm X
  with a trusted extractor; it shows what a CPU check catches, not that S1 is a useful model.
- **Policy flip, P1 to P2, zero retraining** (the arm X pipeline, same weights, same extracted claims):

| | weights retrained | outputs changed | predicted in advance | correct / wrong vs P2 reference |
|---|---|---:|---|---|
| X + rulebook (swap policy file) | no | 764 | **764 predicted from stored claims, sets equal** | 1363 / 265 |
| S1 scored against P2 (no retraining) | no | n/a | n/a | 705 / 509 |
| S2 (retrained on P2, 2,722 s) | yes | 960 vs S1 | a claim-diff heuristic had recall 0.67, precision 0.84 | 1313 / 353 |

  The X flip is exact: applying P2 to the stored claims predicted the changed set, and the
  changed set from re-running the whole pipeline matched (764 = 764). 85 outputs were correct under P1 and wrong
  under P2: these are extraction errors (e.g. a role confusion) that only matter under one policy,
  not an effect of the flip. After retraining, S2 flipped 36 outputs correct-to-wrong relative to S1 and
  its change set could be predicted only approximately.

## 3. Q3: closed-output extractor vs generic LM (sentence-level, 5,390 extractions)

| arm | params | validity | hallucinated output chars (outputs with any) | strict label acc. |
|---|---:|---:|---|---:|
| X, closed vocabulary, constrained decoding | 131,841 | 1.0000 | **0 (0)** | 0.864 |
| X weights, grammar mask OFF | 131,841 | 1.0000 | 0 (0) | 0.864 |
| G generic char LM, same output format | 121,344 | 0.9725 | **7,656 (1,374 outputs)** | 0.659 |

- Hallucinated chars = output chars that are neither a label word/delimiter nor a substring of the
  evidence (G); for X, tokens that are neither a closed label, EOS nor a pointer copy.
- X emitted **0** invalid outputs and 0 hallucinated characters. **The mask was not what made it
  valid**: the same X weights decoded freely were identical (the trained model stays in-grammar), so
  the mask is a *guarantee* here, not a repair. G was invalid on 2.75% of outputs and produced
  hallucinated characters in 25.5% of outputs, mostly misspelled copies of names.
- Accuracy: X 0.864 vs G 0.659 (G is much worse on corrections, 0.55, and negation, 0.70). G+rulebook:
  33.7% wrong ungated. Confound: X also has the pointer head and got 7,000 steps at bs 64 vs 9,000 for
  G; the comparison is "closed pointer architecture vs generic char LM at similar size", not an
  ablation of one design choice. One seed.
- CPU per query, batch 1 (section 6): X 51 ms, G 204 ms (66 forward passes vs 22), 0.90 vs 3.67
  GFLOP.
- X is more auditable than G (copies have provenance, replay checked bit-for-bit; G has no pointers
  to check). Neither is accurate enough alone; the verifier gate is what gives 0 wrong.

## 4. Q2: the correction loop (`corrections_s0.json`)

Corpus 660 outputs (330-odd documents, a second query on shared premises where available). 12
disputes per class (59 wrong outputs were available for class E). **All 12 class-E disputes selected
were the same kind of mistake** (first 12 distinct documents): a sentence where the name is the
*parent* of someone else, labelled as a claim about the name. Class R: P1 gave `conflict_unresolved`
and the reviewer wants the latest claim to win.

| mechanism | n | fixed | outputs changed per fix (mean / max) | predicted in advance | correct to wrong | wrong to correct (others) | same-doc changes | paraphrases right (before to after) |
|---|---:|---:|---|---|---:|---:|---:|---|
| **E-a signed claim override** (no weights) | 12 | **12** | 1.0 / 1 | exact 12/12 | **0** | 0 | 0 | 0 to 0 of 36 (no transfer) |
| E-b fine-tune X, 30 steps lr 3e-4 | 12 | 0 | 553.5 / 611 | no | 6,171 | 94 | 7 | 0 to 0 of 36 |
| E-b fine-tune X, 8 steps lr 1e-4 | 12 | 9 | 95.9 / 99 | no | 831 | 191 | 3 | 0 to 27 of 36 |
| E-c either fine-tune + full replay diff | 12 | 0 shipped (every one had 64 to 71 correct to wrong, rejected) | as E-b | after the fact, 100% of corpus | 0 shipped | | | |
| **R-a signed precedence override** (no weights) | 12 | **12** | 1.0 / 1 | changed set inside the slot's set 12/12 | **0** | 0 | 0 | 0 to 0 of 36 |
| R-b fine-tune silent S1, 30 x 3e-4 | 12 | 12 | 339.6 / 407 | no | 3,166 | 307 | 3 | 0 to 25 of 36 |
| R-b fine-tune S1, 8 x 1e-4 | 12 | 12 | 184.2 / 216 | no | 1,555 | 360 | 1 | 0 to 29 of 36 |
| R-c either + full replay diff | 12 | 0 shipped (103 to 152 correct to wrong each) | | after the fact | 0 shipped | | | |

Reading it:
- **Overrides fix one output with 0 collateral and a prediction that matched exactly**, and the
  overridden records pass the full verifier with replay (24/24; `a.demo_keys` WARN as expected).
  Records outside the changed set stayed byte-identical (659 of 660 on average). Applying the
  override and recomputing the 660 outputs took 0.23 s; the prediction needs no model at all.
- **Fine-tuning is non-local.** The 30-step recipe (copied from ADJ103) wrecked X (0/12 fixed, ~84% of
  outputs changed). The gentler recipe fixed 9/12 and transferred to 27/36 paraphrases (the only real
  generalisation in the table), but flipped 831 correct outputs to wrong over 12 fixes (about 69 per fix, on 660 outputs).
  The full replay diff made all of that visible, at 20 to 40 s of CPU replay per candidate fix here
  (and growing with corpus size); it rejected every candidate. I did not search recipes: a better recipe
  (rehearsal, lower lr, LoRA) might pass the diff, that is *inference*, not measured.
- **The extractor mis-extracting a claim is fixable locally**: yes, via the claim override
  (class E-a), and a human judgment can be recorded at its own trust tier (the verifier emits
  `WARN y.support` for an override that the symbolic reader cannot read). The override does not
  teach the model anything and does not transfer to a paraphrase (0/36 paraphrases correct after the
  override because it is keyed on the input hash). The model-side fix is retraining, which is not local.
- Class R: X has no weights that decide resolution, so there is nothing to fine-tune; the
  correction is a signed precedence pin. The silent arm needs retraining of weights.

## 5. Verifier negative controls (`negative_controls.json`)

42 controls on a 2-claim conflict that P1 resolves by precedence (P1 and P2 differ). All 37 tampered
records are REJECTED; the 3 untampered references and the 2 validly-signed override records are VERIFIED.
A security review found that a signed precedence override bound only the winner id, so the recorded
answer could be replaced (hash refreshed) and still verify. Fixed: the whole resolution is rebuilt from
the verified claims, policy and signed winner and must equal the record field by field (rows N18c to
N18h). Also: claim overrides must carry no model tokens (N17c), arm-S records must carry no claim list
(S3), `WARN x.replay_skipped` when replay does not run, a wider structured-failure catch, size caps on
weights/keys files, and `code_sha256` now also covers `pipeline104.py` and `verify104.py`
(records and samples were regenerated; training `.meta.json` files still hold the training-time hash
over the two core files, and experiment numbers are unchanged: `evaluate104.py` rerun gives a
byte-identical `eval_s0.json`).
Selected rows (the file lists all):

| control | failing check(s) |
|---|---|
| **N6 dropped conflicting claim, digests refreshed** | `m.claims` |
| **N6b dropped claim, entry relabelled none, citation-only** | `m.omitted_claim`, `n.resolution` |
| N6d sentence entry removed | `m.coverage` |
| **N7 policy digest mismatch (record hash refreshed)** | `a.policy` |
| N7b policy spec edited, digest recomputed | `a.policy` |
| N7c policy id swapped to P2, decision kept | `n.resolution` |
| N8 resolution flipped to the losing claim | `n.resolution` |
| N13 source tag escalated (rumor to registry), hashes refreshed | `y.attr`, `n.resolution` (replay also: `r.replay`) |
| N14 claim tier inflated in the claim list | `m.claims` |
| N4 pointer and value moved onto the child's name (bytes consistent) | `p.admissible_pointer`, `y.attr` (copy fidelity also trips because the claim entry no longer matches its tokens' sentence slot) |
| N10 out-of-vocabulary relation label | `g.grammar` |
| N12 misleading `doc_byte` | `c.copy_fidelity` |
| N15 prefilter lie (a sentence mentioning the name skipped) | `m.coverage` |
| N17/N17b/N17c edited or forged override signature; override carrying model tokens | `d.reviewer_claim` |
| N18b to N18h precedence override: winner, answer ("Mallory"), abstained, overridden, disputed, reason, extra winner edited (hash refreshed) | `n.precedence_override` (+ `n.top_level`) |
| N1/N1b weights byte-flip / nudge; N3, N5 | weights hash, record hash, input hash |
| N9 field deleted, N11 too many sentences | `x.malformed`, `x.bounds` |
| S1 candidate sentence omitted (arm S); S2 answer swapped to the other claim's value; S3 claim list on an S record | `d.evidence_bytes`; `n.cpu_resolution`; `x.s_claims` |

Not tested: an adversary who controls both the signing key and the reader. HMAC demo keys are public
by design. The verifier trusts its own reader; a template it does not know cannot be checked.

## 6. Determinism, replay, CPU cost

- **Replay**: X, G and S1 outputs for 300 queries, decoded in two fresh processes, give identical
  record/text digests (`repro_replay.json`, `bit_identical: true`). One machine only; cross-CPU
  replay was not tested. A 300-step X retrain twice under the deterministic flags and twice under default
  multi-threaded flags was bit-identical within each setting, but the two settings give different weights
  (`repro_short.json`, `det_equals_default: false`), so the XLA flags are part of the record.
- **Retrain from the record**: a fresh-process retrain of X (`train104.py X 0 7000`, batch 64, deterministic
  flags) reproduced the recorded weights SHA-256 **bit-for-bit** (`repro_full.json`,
  `matches_recorded_weights: true`; 904cf669...). A first attempt was **invalid** (my repro script
  hard-coded batch size 32 while X trained with 64, so that mismatch meant nothing;
  `repro_full_bs32_invalid_first_attempt.json`); it was fixed and rerun. S1, S2 and G were not retrained.
- **Cost** (`cost_clean.json`, batch 1, 80 queries). The box was **not idle**: a 7,000-step retrain
  and the other repro jobs were running, so wall times are pessimistic.

| path | wall | CPU | forward passes | FLOPs | params |
|---|---:|---:|---:|---:|---:|
| X extract + rulebook + record | 51 ms | 40 ms | 21.8 (2.9 sentences) | 0.90 G | 131,841 |
| X + logits hashes for replay | 61 ms | 48 ms | | | |
| X rulebook alone (Python) | 5 us | 5 us | 0 | 0 | none |
| X verify, citation/support only | 0.50 ms | 0.50 ms | 0 | 0 | none |
| X verify, full replay | 79 ms | 62 ms | | | |
| G extract + rulebook | 204 ms | 175 ms | 66.2 | 3.67 G | 121,344 |
| S silent resolve + record | 40 ms | 33 ms | 6.9 | 0.86 G | 142,081 |
| ADJ rulebook CLI (process start incl.) | 30 to 34 ms | 6 to 9 ms CPU | | rule engine | none |

  Decoding recomputes the whole sequence each step (no KV cache), as in ADJ103. FLOPs = XLA cost
  analysis of one forward at the context length times passes. The model is ~20 times the cost of
  the rulebook step alone, and the audited path (X + hashes) is about 1.5x the unaudited silent
  arm. Tiny scale: this says nothing about LLM-sized models.
- Training wall (shared box, 4 jobs at once): X 2,496 s, G 3,819 s, S1/S2 about 2,720 s each.

## 7. ADJ rulebook (`adj_arm.py`, `adj_arm.json`)

The positive-claim precedence is also written as real ADJ (`claim` table whose rows cite the sentence and
`doc:<sha>#bytes=a-b`; `beats`, `beaten`, `maximal`, `rival`, `answer` rules; P1 = tier and correction
tables, P2 = a `later` table of document order). On X's extracted claims for **799 positive-only
documents**, ADJ equals the Python rulebook on **799/799 under P1 and 799/799 under P2**, 0 bad
citations. Flipping policy is swapping the `beats` rules and tables. **Scope limit:** 151 documents with
a negative claim are not covered; negation (retraction, ties) exists only in the Python rulebook. The
ADJ file's `beats` for P2 uses an explicit order table generated by the CPU from byte offsets.

## 8. What failed or changed from the design, and limitations

- **X is not accurate.** 86.4% sentence-level, a persistent role-confusion error (the queried name as
  *parent* of someone else), and weak out-of-distribution behaviour (ood_tmpl 41%, ood_tag 64%).
  I did not train it longer or add hard negatives; ungated X is wrong on 9.4% of queries.
- **The gate does the defending.** The 0-wrong results (X gated, S1 gated, G gated) come from an
  independent hand-written reader of the same templates. It is the "CPU does the reasoning" idea in
  miniature, and it makes the model largely redundant in-distribution; it is also blind to unseen tag
  phrases (ood_tag: X gated answers 0 of 150, S1 gated lets 7 wrong through).
- **Per-sentence extraction + regex prefilter** instead of whole-document extraction: a design
  change to make 0.13 M-parameter models trainable. Cross-sentence reasoning is entirely in the rulebook.
- **S1 learned the policy only partly** (49% correct, 14.6% wrong) in 5,000 steps; a longer run
  might do better. Its comparison with X is also unequal (X is told what a claim is by the labels, S is
  trained on answers only).
- **G is not given the exact same budget** and has no pointer head; a better LM would do better.
- **Q2 recipes were not tuned** (see section 4). Fine-tune class E disputes were all the same error
  type. 12 disputes per class, one seed.
- **Overrides do not transfer** to paraphrases. Only fine-tuning does, at the cost of collateral.
- Single hop only (no k-hop composition). Single-valued slot by decree. Synthetic, invented names, a
  closed template family, English only. "Correct" is relative to the policy, not to any truth about
  the world. Signatures are symmetric demo keys. Bit-exactness is tested on one machine only.
- A ruff-clean, deterministic design: `ruff check .` passes (`ruff.toml`).
- Compute: about 1.0 h of training wall for the four models in parallel, about 1.5 h of
  evaluation, corrections and repro on top.

## Reproduce

```
python3 -m venv .venv && .venv/bin/pip install -r requirements.txt
cd code/specs/data/adj104-contradictory-sources          # ADJ103 must be importable: ../adj103-rulebook-inference
./reproduce.sh /tmp/adj104 /path/to/adj-lang-cli          # ~3 h on a shared 4-core box
python summarize.py results/                              # prints every table above
python verify104.py results/samples/record_resolved_by_precedence.json \
   --doc results/samples/record_resolved_by_precedence.doc.txt --weights results/weights/X_s0.npz
python adj_arm.py /path/to/adj-lang-cli /tmp/adj.json results/weights
ruff check .
```
Files: `adj104_core.py` (world, policies and rulebook, models, decoding), `pipeline104.py`,
`verify104.py`, `evaluate104.py`, `corrections104.py`, `negative_controls104.py`, `cost104.py`,
`repro104.py`, `adj_arm.py`, `error_breakdown.py`, `train104.py`, `summarize.py`, `reproduce.sh`,
`results/` (JSON, 6 sample records, four weight files, each about 0.5 MB).
