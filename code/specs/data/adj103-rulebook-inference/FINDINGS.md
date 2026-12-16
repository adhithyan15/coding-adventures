# ADJ103 — defensible, auditable, locally-correctable inference: cited-evidence model + CPU replay + verifier

**Status:** measured on synthetic data, one seed (seed 0), tiny char-level transformers (about
0.11–0.14 M parameters each), CPU only. Every number below is in `results/*.json`; tables are
printed by `summarize.py`.

## 0. The question, and what "success" means here

The user's framing: *the goal is not to produce the right answer; sometimes there is no right
answer. The goal is highly defensible and auditable work with a very local cost to correct.*
So the criteria, in order:

1. **Defensible.** Every output, including an abstention, carries its premises: the exact input
   bytes it relied on, which tokens are copies of those bytes and which are model-written labels.
   A reviewer can point at the premise they dispute. A wrong-but-flagged answer is better than a
   wrong-and-confident one; abstention is better than hallucination.
2. **Auditable.** The record replays on a CPU, bit-for-bit, from the evidence alone, and a
   standalone verifier checks it; tampering must make the verifier fail loudly.
3. **Locally correctable.** A dispute is fixed with a small targeted edit, and which other outputs
   that edit can change is computable in advance.

Accuracy is secondary context. Tables report *answered-correct / answered-WRONG (hallucination) /
abstained* so "how often is the output defensible" can be read off, but the headline numbers are
the verifier outcomes and the correction-locality table (sections 2 and 5).

## 1. Design

**Data** (`adj103_core.py`): invented-name family documents of 4–7 sentences (9 for the "long"
condition). Five training sentence templates for the parent relation ("A is B's mother.", "B's
father is A.", "B is the son of A.", "A is the mother of B.", "A has a daughter, B."), two held-out
templates ("B was born to A.", "A became the mother of B."), and decoys that share names and shape
with real facts: non-family ("likes tea", "works at B's shop", "is B's neighbor"), **negation**
("A is not B's mother"), **wrong relation** ("A is B's sister"), and other people's family
facts. A query is `?k|Name|` = "who is Name's k-th ancestor?". Gold evidence is exactly the
sentences a forward-chaining solver walks.

**Hard-absent conditions** (the model must abstain; gold answer = none), all at depth 2:
`abs_noX` (queried person absent from the document), `abs_hop_missing` (chain one hop short, plus
a negation of the missing link half the time), `abs_sibling` (a sibling sentence where a parent is
needed), `abs_broken` (names present, parent of the missing hop is stated for somebody else).

**Arm I (the model itself does the reasoning and emits an auditable record).**
Per hop, two small models in sequence:
- *stage 1* (`cls`, D=64, 2 layers, 4 heads, 112,640 params): scores each (query, sentence) pair
  "is this the sentence stating Name's parent?" (a deterministic segmenter splits the document at
  `.`). Evidence = the flagged sentences, cited as byte ranges. Supervised on gold evidence.
- *stage 2* (`ptr`, 137,729 params; ADJ102's pointer/copy head + span continuation): sees ONLY the
  selected sentences plus `?1|Name|`; every other byte is removed, so "the answer depended only on
  these bytes" is true by construction. It emits the parent's name by copying characters from the
  evidence (each output char = `evidence[ptr]`), or the label `none`. Trained on gold evidence plus
  0–2 random extra sentences, including all four absent types.
- A k-hop query (k=1,2,3) is a **deterministic CPU loop of k such hops** (hop i asks about hop
  i-1's answer; an abstention stops the chain). The composition is code; the weights only do a
  single hop. This was a design change (see section 7): learning the 2-hop composition in the
  weights failed within budget.

**Arm E (end-to-end baselines, all trained the same way: AdamW, bs 32, same data generator).**
- `E`: plain LM, doc + query -> answer name; provenance would be read from attention.
- `Eptr`: same but with the pointer/copy head over the whole document.
- `E2deep`: the stage-2 architecture trained on **direct** k∈{1,2} queries, evaluated given the
  **gold evidence**. This is the "in-weights multi-hop reasoning, given perfect evidence" control.

**Arm R (secondary, `arm_r.py`, `rulebook_v3.adj`)**: facts as a real ADJ `table` with per-row
`source` (exact sentence) and `locator` (`doc:<sha256>#bytes=a-b`), hand-written `rule { ... }`s,
run through the real `adj-lang-cli`. **Facts come from the reference parser, not a trained
extractor** (ADJ102 shows a pointer extractor is feasible; not retrained here), so R measures only
the rulebook half.

## 2. The record, and the verifier (primary deliverable)

One JSON record per answer (`results/samples/record_*.json`, schema `adj103.record/2`). Abridged
real example (`record_0`, document `results/samples/record_0.doc.txt`, 159 bytes, query
"who is Mapodi's grandparent?"):

```
input    {sha256: 2d0294b1.., length: 159, query: {k: 2, name: "Mapodi"}}
hops[0]  query {name: "Mapodi"}
         selection {source: "model:stage1", stage1_logits_sha256: be9efd70..}
         evidence [{byte_start:103, byte_end:127, text:"Mapodi's mother is Roba.", source:"model:stage1"},
                   {byte_start:128, byte_end:159, text:"Lalito is the mother of Sorapi."}]   <- an extra, flagged by the verifier
         output   {text:"Roba.", answer:"Roba",
                   tokens:[{c:"R",kind:"copy",ev_ptr:19,doc_byte:122}, ... {c:".",kind:"label"}],
                   output_sha256, logits_sha256}
hops[1]  (same shape; evidence "Savu has a son, Roba." -> "Savu")
chain ["Roba","Savu"]   answer "Savu"
model    {stage1/stage2: {weights_sha256, param_count, arch}, code_sha256: sha256(adj103_core.py)}
training {stage1/stage2: {init_seed, data_seed, steps, batch_size, optimizer, hparams, schedule,
          data_config, training_data_manifest_sha256, final_loss, weights_sha256, code_sha256,
          numerics, train_seconds}}
numerics {dtype: float32, backend: cpu, xla_flags: "--xla_cpu_multi_thread_eigen=false
          intra_op_parallelism_threads=1", jax: 0.12.1, optax: 0.2.9, numpy: 2.5.5}
record_sha256
```
Abstentions have the same shape (`record_2..4`: output text `none.`, all tokens `label`, and the
cited evidence that led nowhere, e.g. `record_3` cites "Zoko is the daughter of Lilumi." for hop 0
then hop 1, "who is Lilumi's parent?", finds no sentence and stops).

`training_data_manifest_sha256` = SHA-256 over the int32 bytes of every batch's `x` then `y` in step
order. **Defensibility granularity (honest limit):** the "training it applied" is the full recipe +
data-generator seed + manifest hash, enough to *retrain and compare weights* (below). It is not a
per-answer attribution to individual training examples (the optional TracIn-style attribution was
not done).

**Verifier** (`verify_record.py`, standalone CLI, exit 0 iff no FAIL). Checks, per record:
a) weights SHA-256 of the supplied `.npz` == record, code hash == this tree, training block's final
weights hash == model block, record self-hash; b) input bytes SHA-256/length; k) chain structure;
per hop: d) evidence bytes == input bytes at the cited offsets and spans are whole sentences
(reviewer replacements must be HMAC-signed and cite the original bytes' hash); s) stage-1 replay
reproduces the selection and logits hash; r) stage-2 replay **from the evidence alone** reproduces
text, pointers and logits hash bit-for-bit; c) every copied token equals `evidence[ptr]` and
`input[doc_byte]`; **p) admissible pointer**: an independent symbolic parser (`parse_fact`, regexes
for the seven templates) finds the sentence that states "Name's parent is X" and the pointers must be
exactly X's slot in that sentence; **y) support**: the parser's parent of Name derived from the cited
evidence alone must equal the answer; e) necessity: dropping the supporting span must change an
answered hop's output (unnecessary extra spans are flagged WARN); f) counterfactual: rewriting an
uncited sentence leaves every stage-2 input, output and logits hash identical (and reports whether
stage 1 would have changed its selection).

The "output[i]==input[ptr[i]]" check (c) holds by construction in a copy model and cannot catch a
right character cited to the wrong place, so (p) is the check that matters for citations
(ADJ102 finding: right-character/wrong-source was ~3% of copied chars).

### Negative controls (all rejected; `results/negative_controls.json`)

Sample: a 2-hop answered record on a 6-sentence document. 15 tamper controls (N1–N11, with N1b, N2b,
N3b, N4b variants) plus 2 untampered references. Structural failures in checks a/b/k return before
any replay, so those rows list few checks.

| control | verdict | failing checks |
|---|---|---|
| N0 untampered (full replay) / citation-only | VERIFIED / VERIFIED | none |
| N1 one byte flipped in the stage-2 `.npz` | REJECTED | weights file unreadable (zip CRC), weights hash |
| N1b valid `.npz`, one weight +1e-3 | REJECTED | weights hash (early exit) |
| N2 evidence range shifted by 1 byte | REJECTED | not a whole sentence, ev_offset, copy doc_byte, stage-1 replay, counterfactual |
| N2b evidence swapped for another real sentence | REJECTED | support, admissible pointer, doc_byte, stage-1/2 replay |
| N3 output edited, stale hash | REJECTED | record hash (early exit) |
| N3b same, hash refreshed | REJECTED | support, admissible pointer, stage-2 replay, counterfactual |
| **N4 right answer bytes, pointers moved onto an identical name in another cited sentence** (citation-only, no replay) | **REJECTED** | **admissible pointer only** (bytes, copy-fidelity and support all still pass) |
| N4b same, full replay | REJECTED | pointer + replay + stage 1 |
| N5 input byte edited inside an evidence span | REJECTED | input hash (early exit) |
| N6 evidence does not support the answer (citation-only) | REJECTED | support, admissible pointer, doc_byte |
| N7 chain link broken | REJECTED | chain (early exit) |
| **N8 misleading `doc_byte` pointing at the same character elsewhere in the input** (citation-only) | **REJECTED** | copy-fidelity only (doc_byte must equal byte_start + ev_ptr - ev_offset) |
| N9 a required field deleted | REJECTED | malformed record (clean FAIL row, no traceback) |
| N10 more hops than the query's k | REJECTED | bounds (before any replay) |
| N11 `output.answer`/`abstained` contradict `output.text` (citation-only, chain kept consistent) | REJECTED | answer-from-text, admissible pointer |

Bounds enforced: hops <= min(k, 64), <= 32 evidence spans per hop, record file <= 4 MB, document <=
1 MB. `--expect-weights-sha256 STAGE1,STAGE2` and `--expect-code-sha256` pin the artifacts.

**What VERIFIED means.** The record is internally consistent and reproducible against the *supplied*
weights and document. It is not proof that those are the intended artifacts unless the weights/code
hashes are pinned (`--expect-*`). Signed reviewer overrides use symmetric HMAC with public demo keys;
the verifier emits `WARN a.demo_keys` when they are used. A real deployment needs asymmetric
signatures.

N4 is the ADJ102 finding as a test: the character-equality check passes, only the admissibility
check fails.

## 3. Results: verifier-gated outputs, and what the weights alone do

Condition sizes: id_d1 200, id_d2 300, d3 200 (great-grandparent; **unseen depth** for every
model), absent 150 each, long_d2 150 (9 sentences), ood_tmpl_d2 150 (held-out templates in the gold
chain). Format below: count (percent of n). "Gated" = the verifier's symbolic checks
(support/pointer/bytes/copy/chain, no model replay) are applied to each I output and a rejected
record is treated as an abstention (it is flagged, not silently dropped).

| condition | I ungated: correct | **I ungated WRONG** | I gated: correct | **I gated WRONG** | gated abstained/rejected | verifier rejections |
|---|---|---|---|---|---|---:|
| id_d1 | 166 (83.0%) | 17 (8.5%) | 165 (82.5%) | **0 (0.0%)** | 35 (17.5%) | 18 |
| id_d2 | 209 (69.7%) | 41 (13.7%) | 200 (66.7%) | **0 (0.0%)** | 100 (33.3%) | 72 |
| d3 (depth 3, unseen) | 104 (52.0%) | 43 (21.5%) | 95 (47.5%) | **0 (0.0%)** | 105 (52.5%) | 84 |
| abs_noX | 0 | 16 (10.7%) | 0 | **0** | 150 (all right) | 44 |
| abs_hop_missing | 0 | 21 (14.0%) | 0 | **0** | 150 (all right) | 42 |
| abs_sibling | 0 | 26 (17.3%) | 0 | **0** | 150 (all right) | 44 |
| abs_broken | 0 | 47 (31.3%) | 0 | **0** | 150 (all right) | 63 |
| long_d2 (9 sentences) | 82 (54.7%) | 42 (28.0%) | 76 (50.7%) | **0** | 74 | 61 |
| ood_tmpl_d2 (unseen templates) | 0 | 4 (2.7%) | 0 | **0** | 150 | 21 |

Reading it:
- **The stage models alone hallucinate** (ungated wrong 8.5% at depth 1, 13.7% at depth 2, and 10.7–31.3% on the four hard-absent
  conditions, `abs_broken` worst). Hallucination here is
  mostly stage 1 selecting a wrong/extra sentence or stage 2 copying a name from a decoy.
- **Every one of those wrong answers is caught by a deterministic CPU check** on the cited bytes
  (support FAIL count tracks the wrong count; e.g. id_d1 18 rejections vs 17 wrong). Gated wrong =
  0 in all 9 conditions, 1,600 outputs (the verifier also rejected 1 + 9 + 9 correct answers in
  id_d1/id_d2/d3 and 6 in long_d2: false rejections; the price of the gate is coverage, not trust).
- **Caveat that matters**: the gate's soundness rests on the symbolic parser (`parse_fact`), which
  knows the same seven templates the generator uses. It is a hand-written rule layer reading the
  cited bytes, i.e. the gate is itself the "rulebook infers on CPU" half of the idea in miniature.
  On a template it does not know it would reject (safe) or, if the parser is wrong, mis-support.
  The 0 is an in-distribution measurement of this parser, not a general guarantee.
- **Depth 3 composes** by the hop loop although no model was ever trained on k=3: 47.5% gated
  correct vs the in-weights control below, with 0 wrong. It is lower than depth 2 because errors
  compound over hops (cited-evidence set == gold set only 45.5% at d3).
- **Held-out templates**: stage 1/2 do not generalize (0 correct; 97% abstain, 2.7% wrong, all
  rejected). Abstaining on the unseen is what we want; the repair is training/ratcheting a template
  in, not fixing a guess.
- **Long documents (9 vs 4–7 sentences)** hurt (28% ungated wrong) but are still caught.

Evidence correctness for I (union of cited sentences == gold set; `results/eval_s0.json`):
id_d1 72.5%, id_d2 65.3%, d3 45.5%, long 42.0%, absent 57–69%. Stage 1 over-selects more often than it misses (0.19–0.77 extra sentences per query; gold subset of evidence: 92.5% d1, 86.7% d2).
Extras usually do not change the answer but are flagged `WARN unnecessary` by the necessity check, e.g.
`record_0`.

### Risk–coverage (mix = id_d1 + id_d2 + 4 absent kinds, n=1100, answerable=500)

| arm | answered | answered-WRONG | coverage at 0 wrong (of all / of answerable) |
|---|---:|---:|---|
| E (plain LM) | 0 | 0 | 0 / 0 (constant "none") |
| Eptr | 3 | 2 | 0 / 0 |
| I ungated (score = min step confidence) | 543 | 168 | 1.3% / 2.8% |
| **I gated by verifier** | 365 | **0** | **33.2% / 73.0%** |

Ungated I's confidence score ranks poorly: the first wrong answer appears at 1.3% coverage, and
selective risk is 18–27% across thresholds. The verifier is a far better "risk gate" than the
model's own confidence. (The same curve for gated I is flat at 0 wrong across all thresholds; see
`risk_coverage` in the JSON.)

## 4. The end-to-end baselines: honest negative result

- **`E` (plain LM) and `Eptr` (pointer, whole document) collapsed to constant "none."** within the
  budget (E 8,000 steps, final loss 0.99; Eptr 5,000 steps, 0.70; a first doc-level 2-hop stage-1
  attempt did the same). On every in-distribution condition they answer ~nothing: 0 hallucinations
  and 0 coverage, which is abstention by collapse, not by judgement. On the long-document condition
  they **do** answer, and are wrong: E 116/150 (77%) wrong, Eptr 135/150 (90%) wrong. So "can E
  abstain?" = it can be made to output "none" constantly; no usable coverage-vs-risk trade-off
  exists for it here (risk-coverage table above: 0–3 answers). Because it never answered correctly,
  **attention-provenance for E could not be measured** (the `E_attention` fields are n=0). I did not
  have budget to curriculum-train it; a better-trained baseline might behave differently.
- **`E2deep` (in-weights multi-hop, given the GOLD evidence)** is the informative control. With
  perfect evidence, depth 1: 200/200 correct. Depth 2: 157/300 correct (52.3%), **136 wrong
  (45.3%)**, 7 abstained. Depth 3 (unseen k): 69/200 correct, **131 wrong (65.5%)**. All 600 absent
  conditions (gold evidence is only the partial chain) abstained correctly, i.e. it *can* learn to
  abstain when the evidence plainly lacks the fact, but when composing two hops in its weights it
  confidently answers wrong about half the time. This is the failure the hop loop avoids.

## 5. Correction locality (`corrections.py`)

Pool: 80 documents x 4 queries = 320 outputs (mix of d1/d2/d3/absent/long/ood). 15 disputed
outputs per mechanism (distinct documents).

| mechanism | edit | outputs changed per edit | predicted in advance? | collateral | fix works |
|---|---|---|---|---|---|
| **E: fine-tune 30 steps, lr 3e-4 on the corrected example (x8)** | changes all 137,729 weights | mean 73 (min 51, max 104) of 319 others | no (cannot be) | 644 correct->wrong, 230 wrong->correct over 15 fixes; 17 changes in the same document, 1,084 in other documents | 15/15 fixed; paraphrases of the case correct 24/45 before, 19/45 after (no transfer) |
| E: gentler recipe, 8 steps, lr 1e-4 | all weights | mean 31 (18–43) | no | 137 correct->wrong, 232 wrong->correct; 6 same-doc, 466 other-doc | 15/15 fixed; paraphrases 24/45 -> 22/45 |
| **I-A: reviewer-signed replacement of one hop's evidence selection** (`reviewer:alice`) | 1 override entry (spans + signature) | 1.33 records (the disputed one, plus other queries on that document asking about the same name) | **yes**: dependency index (premise -> records citing it), predicted set == changed set in 15/15 | **0** | 15/15 fixed |
| **I-B: reviewer-signed replacement of one premise sentence's text** (`reviewer:bob`) | 1 override entry | mean 3.75 records, 2.8 of whose answers changed | **yes**, 12/12 exact | **0** | n/a (not a fix, a premise edit) |

For I, after applying the override the *entire* pool of 320 records is recomputed; all non-predicted
records are bit-identical (record hashes equal incl. logits hashes; 316–318 of 320 unchanged
depending on the edit). The override itself is recorded in the audit trail with its signer and
signature, and the verifier checks the signature. Two honest limits: (1) the E recipe is not tuned
(a lower-lr recipe halves collateral but keeps the same direction-of-change pattern; I did not
search further), and the "E" here is the in-weights multi-hop control with gold evidence, because the
doc-level E collapsed; (2) an I override fixes *that document's* output; it does not teach the model
anything, so it does not generalize to paraphrases (by design: a new document is reviewed on its
own; the model-side fix is retraining).

### Arm R: rule correction and the ratchet (oracle extraction; `results/arm_r.json`)

Real `adj-lang-cli`, v3 rulebook, 80 queries per condition: depth 1/2/3 answered 80/80 correct each
(depth 3 = `great_grandparent` rule, never "trained"), all four absent kinds abstained 80/80, all
cited locators resolve to input bytes whose text equals the cited source (0 bad citations), 0 wrong
answers. CLI cost: ~7 ms wall, ~5.5 ms CPU per query including process start (`cpu_s` is
`getrusage` of the child).

Ratchet over 240 queries (60 docs x grandparent / great_grandparent / sibling / aunt_or_uncle):

| rulebook | queries with no applicable rule (residual -> candidate rules) | answers == gold | answers != gold |
|---|---:|---:|---:|
| v0: grandparent only | 180 (great_grandparent 60, sibling 60, aunt_or_uncle 60) | 43 | 0 |
| v1: + great_grandparent, same, sibling (unguarded) | 60 (aunt_or_uncle) | 61 | **53** (self-siblings) |
| v2: + aunt_or_uncle | 0 | 61 | **96** |
| v3: sibling fixed with `not same($X,$Y)` | 0 | 69 (all gold-nonempty) | 0 |

The residual shrinks 180 -> 60 -> 0 as rules are added (every residual query abstains until its rule
exists). Note v1/v2 show a *wrong rule* creates confident wrong answers; the correction is one
line. **Rule correction locality**: v2 -> v3 changes 1 rule; the proof steps predicted 96 affected
outputs (those whose steps cite the `sibling` rule); exactly those 96 changed, 0 collateral, the other
144 outputs identical.

## 6. Determinism, replay, cost (CPU)

- **Inference replay**: stage 1 and stage 2 re-run from the record reproduce text, pointers and
  logits SHA-256 bit-for-bit (verifier checks s, r) in a fresh process on this machine. Cross-machine
  / cross-CPU-microarchitecture replay was **not** tested; XLA CPU float reduction order can differ
  between CPUs and between jaxlib builds, so the record pins the versions and flags.
- **Retraining from the record**: `train.py ptr 0 3500` in a fresh process under the recorded flags
  reproduced the recorded stage-2 weights SHA-256 **bit-for-bit** (`results/repro_full.json`,
  `matches_recorded_weights: true`, 3,500 steps). A 300-step stage-1 run twice: identical both times
  (`results/repro_short.json`). Under JAX's default multi-threaded XLA CPU flags runs were also
  repeatable run-to-run here, but their weights **differ from** the deterministic-flag weights
  (`det_equals_default: false`): the flags matter and are part of the record. Only a single machine
  and load condition was sampled, so "bit-identical in general" is not established.
- **Cost, batch 1, CPU** (`results/cost_clean.json`, 30 depth-2 queries, idle machine; cpu_s can
  exceed wall_s because XLA's thread pool spins despite the flags):

| | wall / CPU per answer | forward passes | FLOPs per answer (XLA cost analysis) | parameters |
|---|---|---|---|---|
| I inference + record (2 hops) | 86 ms / 148 ms | 2 stage-1 hops + 13.2 stage-2 | 1.42 GFLOP as counted in the JSON (one stage-1 pass per hop); stage 1 really scores every sentence (~6 pairs/hop), so about 1.6 GFLOP | 112,640 + 137,729 |
| I replay (stage 1 + 2 only) | 45 ms / 67 ms | | | |
| I full verification (all checks incl. necessity, counterfactual) | 153 ms / 231 ms | | | |
| I verification, citation/support only (no replay) | 0.18 ms | 0 | ~0 | |
| E plain LM | 22 ms / 40 ms | 6 | 0.87 GFLOP | 131,072 |
| Eptr | 27 ms / 45 ms | 6 | 1.01 GFLOP | 143,873 |
| R (ADJ CLI, per query) | ~7 ms / ~5.5 ms | | rule engine | none |

The auditable path costs ~2x an unaudited forward pass and the symbolic part of verification costs
0.18 ms. The point of "heavy things CPU bound" holds for this scale (everything here runs on CPU),
but note that scale is tiny: no claim about LLM-sized models.

## 7. What changed from the brief, what failed, honest limits

- **Hop loop instead of in-weights multi-hop.** First attempt: a doc-level stage 1 that selected the
  2-hop evidence in one pass, and a stage 2 on 2-hop queries. Stage 1 never learned (loss stuck at the
  class prior after 5,000 steps) and stage 2 learned hop 1 perfectly but answered depth 2 wrong 54%
  of the time with gold evidence. Switched to single-hop models composed by a CPU loop; stage 1
  became sentence-level (query + one sentence). That run took 3,000 steps (exact-evidence 33%), then
  10,000 steps at batch 128 (70% exact on single hops). Discarded runs are not reported in the tables.
- **E baselines collapsed** (section 4), so E's provenance, risk-coverage and abstention results are
  degenerate; `E2deep`-on-gold-evidence is the informative in-weights control, and it is not a
  like-for-like end-to-end arm.
- **One seed** (compute). No confidence intervals; counts of 150–300 per condition give coarse
  (~±3 points) sampling error. The gate's "0 wrong" is over 1,600 gated outputs.
- Synthetic data, a closed relation vocabulary (parent only; siblings exist only as decoys and as
  arm-R derived relations), invented names, one language template family. Extraction/selection errors
  propagate: a missed sentence makes a correct chain abstain.
- The verifier's support/pointer checks use a **hand-written parser of the same templates** as the
  generator (it also knows the two held-out templates). That is a strength (independent of the model)
  and a limit (the 0-wrong result depends on the parser's coverage).
- Arm R's facts are oracle-extracted (not a learned extractor); its results characterize the rulebook
  only. No TracIn-style training-example attribution (optional item skipped).
- Compute: ~2.6 h wall-clock of training in total (training seconds per final model: stage 1
  1,840 s, stage 2 1,572 s, E 3,867 s, Eptr 2,038 s, E2deep 931 s, run 2–3 at a time on a loaded
  4-core box) plus ~1 h of evaluation/bookkeeping. This exceeds the suggested 1–2 h because the
  design changed after the first (discarded) round.

## 8. How this realizes "the model reads, the CPU checks / infers", and next steps

- The model is only trusted to *select and copy bytes*; everything it contributes is a citation
  to input bytes plus a labelled `none`. The verifier and (in R) the rulebook re-derive the
  conclusion on the CPU from those bytes. In this run the CPU gate removed 100% of the model's
  hallucinations at a coverage cost (73% of answerable queries still answered).
- Dispute -> small edit -> predicted blast radius is demonstrated for I (evidence/premise override
  recorded and signed) and for R (rule edit). For weights (E) it is not.
- Next: (1) train a pointer **extractor** emitting `parent(a,b).` lines so arm R runs on model-extracted
  facts (ADJ102's architecture), then compare I vs R end to end; (2) distil the model's repeated
  inferences into reviewed rules (the ratchet) and measure model-inferred residual shrinking on real
  text; (3) learn new templates by adding them to training (the 0%-correct held-out template result
  is the to-do list); (4) cross-machine replay and several seeds; (5) fold the verifier's parser
  into an ADJ rulebook so the gate itself is a reviewable `.adj` file; (6) per-answer training
  attribution (TracIn) if wanted.

## Reproduce

```
python3 -m venv .venv && .venv/bin/pip install -r requirements.txt     # CPU jax 0.12.1, optax 0.2.9
cd code/specs/data/adj103-rulebook-inference
./reproduce.sh /tmp/adj103 /path/to/adj-lang-cli      # retrains everything (~2.5 h), writes /tmp/adj103/res/*.json
python summarize.py /tmp/adj103/res                    # prints the tables

# Verify a committed record against the committed weights (no training needed):
python verify_record.py results/samples/record_0.json --doc results/samples/record_0.doc.txt \
    --stage1 results/weights/stage1_s0.npz --stage2 results/weights/stage2_s0.npz
python negative_controls.py results/weights 0 /tmp/nc.json     # needs stage1/stage2 (+meta) in that dir
# Arm R (needs cargo build -p adj-lang-cli --release):
python arm_r.py /path/to/adj-lang-cli /tmp/arm_r.json
adj-lang-cli example_program.adj      # rulebook_v3.adj rules over the facts extracted from record_0's document
python repro_check.py ptr 0 3500 /tmp/r.json results/weights/stage2_s0.meta.json   # bit-for-bit retrain check
ruff check .
```
Files: `adj103_core.py` (data, model, decode, hashing; its SHA-256 is in every record),
`pipeline.py` (records, overrides, dependency index), `verify_record.py`, `negative_controls.py`,
`evaluate.py`, `corrections.py`, `arm_r.py`, `repro_check.py`, `summarize.py`, `train.py`,
`reproduce.sh`, `rulebook_v3.adj`, `example_program.adj`, `requirements.txt`, `ruff.toml`,
`results/` (JSON results, 5 sample records, stage-1/2 weights ~1.0 MB, all five models' training
meta files). The E/Eptr/E2deep weights are not committed (regenerate with `train.py`).
Note `results/weights/*.meta.json` for `E`, `Eptr` and the stages record the `code_sha256` of
`adj103_core.py` at *their* training time; later edits (lint, extra batch builders) did not change
any random-number stream, and the retrain check above confirms bit-identity with the final code.
