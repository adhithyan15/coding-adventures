# ADJ102 — pointer provenance: a tiny transformer that says where each output character came from, and can be checked

**Question.** Can a small transformer be made to report, for every output token,
*which input position it came from* — as a claim a CPU can verify — instead of us
inferring provenance from attention weights after the fact?

**Short answer.** On a toy copy task, yes: when the model's output character *is*
`input[pointer]` (copy-only decoding), the pointer is a first-class, checkable
claim. It beats the best attention head on provenance, never confuses a decoy for
the record on the trained lengths, and keeps working (with decay) on values up to
twice as long as it ever saw. It is **not** a solved problem: on 7–8 character
values only ~73% of whole answers are exactly right, and a few percent of the
pointer's claims cite the wrong place (including a decoy) even when the character
is right (see "Honest limits" — one claim in the original summary did not survive
checking).

Everything here is a **toy** (character-level, ~0.1 M-parameter model, a
synthetic `k=v;` lookup). It says nothing yet about open-ended generation.

## Why attention is not provenance

- The usual cheap provenance is "the source is where attention was highest."
  Jain & Wallace (2019), *Attention is not Explanation*, show attention weights
  frequently do not track which inputs actually determine the output.
- Our own probes in this repo agree with the spirit of that result:
  **ADJ75** (`adj75-attention-probe`) found a headline attention effect that was a
  length-normalisation artifact (raw attention to the load-bearing span went *down*);
  **ADJ82** (`adj82-attention-revisited`) re-measured during generation and found
  routing that is real but *conditional* on what is actually copied; **ADJ85**
  (`adj85-attention-cross-family`) replicated that conditional ~1.4–1.6x in three
  model families. Attention carries information about what is being copied, but it
  is a *proxy* whose reliability we had to re-derive each time.
- Here we ask the sharper question: if a model is *built* so that copying happens
  through an explicit pointer, is the provenance claim then true and checkable?

## Setup

Input: source records `key=value;` (3–5 records for training), then a query
`?key|`. Target: `row(key,value).` — the key and value characters must be copied;
`row(`, `,`, `).` and EOS are template the model generates.

```
dose=ab3;rate=x9;days=ab3;?dose|row(dose,ab3).
                     ^^^ decoy: same value under another key
```

In **50%** of examples another record (the *decoy*) holds an identical value, so
"right characters" and "right position" can disagree. A key character has two
honest sources (its record copy and the query copy); a value character has exactly
one (its record's value position); a template character is `GEN`.

Splits (1000 test items each, same test data for every arm):

| split | value length | seen in training? |
|---|---|---|
| `id` | 2–4 chars | yes (3–5 records) |
| `ood` | 5–6 chars | no (3 records) |
| `ood2` | 7–8 chars | no (3 records) |

Model: character-level decoder-only transformer, pre-LN, D=64, 2 layers, 4 heads,
context L=80, written by hand in JAX. AdamW (lr 1e-3, warmup 200 + cosine to 5%),
batch 64, **5000 steps**, **3 seeds (0, 1, 2)**. No data was reused: every batch is
freshly generated.

## Arms

| arm | what it is |
|---|---|
| `lm` | plain LM, next-token loss only. Provenance read from attention: argmax of the best (layer, head), **chosen on the test set** — a generous readout. |
| `joint` | LM + a pointer head scoring every earlier input position plus a `GEN` slot; loss = token CE + negative log of the *marginal* probability over all valid sources. Token head still emits. Also evaluated in **copy-only** mode: if the pointer says `j != GEN`, the emitted char is `input[j]`. |
| `cont` (v2) | `joint` + *span continuation*: the previous step's pointer `prevsrc` is fed back as an input embedding (the character after the span just copied) and a learned bias `calpha` is added to the pointer logit at `prevsrc+1`. Length-agnostic by construction. In training `prevsrc` is the gold source, always the **first** valid one (the record copy of a key). |
| `cont2` (v3, final) | `cont`, but in training `prevsrc` is a **random valid source** (record or query copy), matching what the model does at decode. |

## Metrics

- **Whole answer correct**: free-running greedy decode (the model's own pointer
  choices feed `prevsrc`; no gold leaks), exact string match of `row(k,v).`+EOS.
- **Copied chars correct**: teacher-forced accuracy on key and value characters.
- **Provenance correct**: the claimed source is one of the valid sources for that
  character (pointer head argmax; or best attention head's argmax for `lm`).
- **Decoy picked**: on value characters of items that have a decoy, how often the
  claim is the decoy's position.
- **Edit claimed source, output follows**: overwrite the character at the claimed
  source with a different one; does the output at that step become it?
- **Edit decoy, output unchanged** (negative control): overwrite the decoy's copy;
  the output must not move.

## Results

Cells: mean over 3 seeds. Regenerate with `python summarize.py` (full tables with
min..max across seeds are in `tables.md`).

**Provenance of the numbers.** The `lm` baseline row comes from the **v2** run
(`results/v2`, arms `lm,joint,cont`) and `cont2` from the **v3** run
(`results/v3`). Both used the same 3 seeds, 5000 steps and test data; the `lm`
code path is byte-for-byte the same in v2 and v3 (diff of the two scripts touches
only `cont`/`cont2` and diagnostics), and the v1 run reproduces v2's `lm`/`joint`
numbers exactly. `cont` seed 0 re-run under v3 reproduced v2's seed-0 `cont`
numbers exactly (0.1% / 0% / 0% whole-answer), so the pipeline is deterministic.
(`steps=5000` and `n_test=1000` are recorded in the shell commands of the run, not
in the result files.)

### Headline: attention baseline vs `cont2` (copy-only emission)

| metric | split | `lm` (attention) | `cont2` (pointer) |
|---|---|---:|---:|
| Whole answer correct | id / ood / ood2 | 99.2 / 87.3 / 62.0 | **99.9 / 91.1 / 73.0** |
| Copied chars correct | id / ood / ood2 | 99.9 / 98.8 / 95.7 | 100 / 99.6 / 98.8 |
| Provenance correct | id / ood / ood2 | 91.6 / 88.2 / 83.5 (best head, oracle-chosen) | **100 / 98.4 / 95.6** (pointer) |
| Decoy picked | id / ood / ood2 | 3.4 / 17.5 / 22.7 (best head) | 0.0 / 1.6 / 4.2 |
| Edit claimed source, output follows | id / ood / ood2 | 98.0 / 90.3 / 86.6 (attention claim) | 100 / 97.3 / 92.5 (pointer claim) |
| Edit decoy, output unchanged | id / ood / ood2 | 96.6 / 79.8 / 72.0 | **100 / 99.6 / 99.4** |

Notes: `lm` provenance varies a lot by seed (id: 81.5, 96.0, 97.2). The `cont2`
"copied chars" row is copy-only emission; with the token head emitting it is
100 / 100 / 99.9 (same pointer, so provenance is unchanged). `lm` has no pointer;
its "edit claimed source" test edits the position its best attention head
points at, and the edit mostly does propagate, so the attention readout is
*informative* — it is just wrong more often and gives no way to say "generated."
`cont2`'s attention heads are not trained to be interpretable (their provenance is
18–32%); that is irrelevant to its pointer claim.

### The ladder of arms (whole answer correct, copy-only, mean of 3 seeds)

| arm | id | ood | ood2 | provenance (pointer) id / ood / ood2 |
|---|---:|---:|---:|---:|
| `joint` (v1/v2) | 99.8 | 11.5 | 0.0 | 100 / 84.9 / 70.2 |
| `cont` (v2) | 8.5 | 4.6 | 4.9 | 100 / 97.5 / 93.0 |
| `cont2` (v3) | 99.9 | 91.1 | 73.0 | 100 / 98.4 / 95.6 |

## Two failures and their fixes

### Failure 1 (v1 `joint`): the pointer learned "values are at most 4 characters"

`joint` is perfect in distribution but collapses on longer values (whole answer
11.5% on 5–6, 0.0% on 7–8). Per value-character offset (`ptr.prov_acc_off*`, mean of
3 seeds, `ood` split):

| value-char offset | 0 | 1 | 2 | 3 | 4 | 5 |
|---|---:|---:|---:|---:|---:|---:|
| `joint` pointer provenance | 98.9 | 99.9 | 99.9 | 97.2 | **14.8** | **0.0** |
| `joint` copy-only char acc | 99.1 | 99.9 | 99.9 | 97.4 | 24.7 | 0.0 |

Offsets 0–3 (seen in training) are fine; offsets ≥ 4 never occurred, and the
pointer cannot find them. (On `ood2` the pointer provenance at offsets 4–7 is 29.4 / 0.0 / 0.0 / 0.0%.) The head had
memorised an absolute "value length ≤ 4" template, not "keep copying until the
value ends."

**Fix (v2 `cont`):** span continuation (`prevsrc` embedding + `calpha` bias toward
`prevsrc+1`). Teacher-forced, this works: `cont` pointer provenance at offsets 4/5
on `ood` is 90.6 / 79.6, and copy-only char accuracy 98.2 / 94.5.

### Failure 2 (v2 `cont`): whole answer ≈ 9% although every teacher-forced number looks fine

`cont` has 100% provenance and ~100% copied chars in distribution, yet free-running
whole-answer accuracy is **8.5% id** (per seed 0.1 / 23.5 / 1.9) and 4.6 / 4.9% on
`ood`/`ood2`. First-failure histogram (seed 0, `results/v3/results_cont.json`,
`diag.cont/copy/first_bad`): on `id`, **999 of the 1000 items fail first at target
position 7, 8 or 9 (507 / 412 / 80)** — which is exactly the **comma after the
key** (key lengths 3, 4, 5 put the comma at 7, 8, 9; the single success is the
only item not listed).

Cause: when free-running, the key characters were copied from the **query** copy
(`?key|`) for **100% of key characters** (3667 query / 0 record on `id`, seed 0),
whereas the training `prevsrc` was always the **record** copy (the first valid
source). The step that predicts the comma is conditioned on "the character after
the span I just copied": `=` after a record copy, `|` after the query copy. The
model had never seen the `|` continuation input during training. (This
explanation follows from the code and the diagnostics; it was not separately
ablated.) Teacher-forced evaluation fed the gold record copy and therefore hid the
problem entirely.

**Fix (v3 `cont2`):** train with a random valid `prevsrc`. The free-running
pointer still picks the query copy for 100% of key characters (3667 / 0 — so the
preference was not the bug, the train/decode mismatch was), but now the
continuation input is in-distribution: id whole answer 0.1% → **100.0%** (seed 0),
and 99.9 / 91.1 / 73.0 across 3 seeds.

## What this shows

1. Making the pointer the *mechanism* of copying turns provenance into a checkable
   claim. In copy-only mode `output[i] == input[ptr[i]]` is true by construction
   and a CPU can assert it on every copied character in O(1).
2. The pointer is a better provenance source than the best attention head:
   100 / 98.4 / 95.6% vs 91.6 / 88.2 / 83.5% (and the head is oracle-picked per
   split), decoy confusion 0 / 1.6 / 4.2% vs 3.4 / 17.5 / 22.7%, and the
   negative control (edit the decoy) leaves `cont2`'s output unchanged 100 / 99.6 /
   99.4% of the time vs 96.6 / 79.8 / 72.0% for `lm`.
3. Counterfactual faithfulness for the claim: editing the claimed source changes
   the output 100 / 97.3 / 92.5% of the time.
4. Provenance did not cost accuracy here: `cont2` whole-answer is at least as good
   as the plain LM at every length (99.9 / 91.1 / 73.0 vs 99.2 / 87.3 / 62.0).
5. The bugs were instructive: both failures were invisible to teacher-forced
   metrics and appeared only free-running. Any provenance mechanism that feeds its
   own claims back must be evaluated free-running.

## Honest limits

- **A toy copy task, not open generation.** Characters, a 12-word key set, a fixed
  `row(k,v).` template, one query. Nothing here shows the approach carries to
  free text, paraphrase, or multi-hop answers.
- **Whole-answer accuracy on 7–8 character values is only ~73%** (68–76% by
  seed), 91% on 5–6. The model fails on lengths it never saw.
- **The misses are not purely "wrong or missing characters"; false citations
  exist.** (This corrects the claim in the planning summary, which I could not
  verify and which the data contradicts.) What the result files do show,
  teacher-forced, for `cont2` on `ood2`:
  - the pointer essentially never says `GEN` on a value character (0.0% at every
    offset), so there is no "I made this up" escape hatch being used; misses are
    pointers at invalid positions;
  - 4.4% of copied-character provenance claims are invalid, but only 1.2% of
    copied characters are wrong in copy-only mode, so **at least ~3.2% of copied
    characters are the right character cited to the wrong place** (this includes
    the 4.2% of decoy-bearing value characters where the decoy is cited);
  - per offset, invalid claims grow with position: 0.3 / 0.5 / 0.2 / 1.2 / 5.6 /
    13.0% at offsets 0–5 on `ood`, up to 17–18% at offsets 6–7 on `ood2`, where
    wrong characters are only ~5%.
  - The free-running first-failure histogram (summed over seeds, `ood2`, top
    entries) is dominated by value positions 13–16 and the template characters
    right after them (`gen_pos15–17`): the answer is cut short or run on, i.e. a
    mix of wrong/missing characters and wrong stopping, not only characters.
  - The CPU check `output[i] == input[ptr[i]]` passes by construction in copy-only
    mode, so it **cannot** catch a right-char/wrong-place citation. Catching it
    needs an independent check that `ptr[i]` lies in the span the engine expects
    (e.g. the queried record's value), which the ADJ side knows and the model does
    not.
- I did not save model weights, so per-example free-running pointer claims (e.g.
  how many *whole answers* contain a false citation) cannot be recomputed from the
  result files; that needs a re-run.
- 3 seeds, 1000 test items, 5000 steps: ranges are given in `tables.md`; some
  differences (e.g. lm vs `cont2` whole answer on `id`) are within seed noise.
- The `lm` provenance baseline is generous (best head chosen on the test set) and
  is *not* a trained provenance mechanism — it is the "read the attention" method
  as practised.
- `lm` baseline numbers come from the v2 run and `cont2` from v3 (see above), 3
  seeds each.

## How it fits the ADJ pipeline

The model **proposes** an answer together with a pointer per character
(`ptr[i]`, `GEN` allowed). A CPU check confirms `output[i] == input[ptr[i]]` and
that `ptr[i]` points where the engine's record says the answer lives. The ADJ
engine **decides** whether the cited span supports the claim, and `adj-verify`
**replays** the decision from the cited spans. The model never has to be trusted:
its provenance is a hypothesis the checker accepts or rejects, and the
counterfactual edit tests in this experiment are the kind of check a replay can
do cheaply.

## Next experiments

1. **Absent-answer test.** Queries whose key is not in the source: the model must
   emit `GEN` / "not in source" rather than point at a plausible-looking position.
   Today's training never asks this, so we do not know if the `GEN` slot refuses
   when it should.
2. **Free-text generation with a `GEN` slot.** Keep the pointer, let the token head
   write connective text, and measure whether copied spans stay checkable when most
   of the output is generated.
3. Free-running (not teacher-forced) pointer-claim validity per whole answer, with
   weights saved, to quantify false citations directly; and a span-level validity
   check from the engine side.
4. Longer lengths and more seeds to tighten the 7–8 character number.

## Files

| file | what |
|---|---|
| `pointer_provenance.py` | final script, all four arms (`lm`, `joint`, `cont`, `cont2`) |
| `summarize.py` / `tables.md` | regenerates / holds the tables |
| `results/v1`, `results/v2`, `results/v3` | per-seed result JSON and training logs |
| `history/provexp_v1.py`, `history/provexp_v2.py` | frozen earlier scripts that produced `results/v1` and `results/v2` (the final script reproduces their arms; kept for traceability) |
| `requirements.txt` | pinned versions |

The large per-run `out_*.jsonl` stdout captures (3–13 KB each, duplicating
`results_*.json`) were not copied.

## Reproduce

Versions: Python 3.13, `jax==0.12.1`, `optax==0.2.9` (CPU), see `requirements.txt`.

```
cd code/specs/data/adj102-pointer-provenance
python3 -m venv .venv && .venv/bin/pip install -r requirements.txt

# usage: pointer_provenance.py STEPS SEEDS N_TEST OUT.json [ARMS]
# baseline + joint + cont (v2 results; ~10-20 min per seed per arm on CPU)
for s in 0 1 2; do
  .venv/bin/python pointer_provenance.py 5000 $s 1000 results/v2/results_s$s.json lm,joint,cont
done
# final arm (v3 results; ~10-11 min per seed)
for s in 0 1 2; do
  .venv/bin/python pointer_provenance.py 5000 $s 1000 results/v3/results_cont2_s$s.json cont2
done
python3 summarize.py > tables.md
```

(The committed `results/v3/results_cont2.json` is the seed-0 run, `_s1`/`_s2`
the other seeds, and `results_cont.json` the seed-0 `cont` re-run.) Smoke test:
`python pointer_provenance.py 300 0 100 /tmp/smoke.json cont2` (~1 min; prints
loss lines to stderr and one JSON row per split).
