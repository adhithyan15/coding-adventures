# ADJ88 — HLE 10-item 6-arm run + byte-provenance coverage gate

> **Item text removed 2026-12** because the source dataset's terms do not permit redistribution; re-fetch by ID from the official release to reproduce. Removed here: raw per-item run files and item/gold text. Aggregates, analysis code and our own findings are kept. See `code/specs/data/BENCHMARK-CONTENT-POLICY.md`. Scripts that need the removed files read them from the directory named by an environment variable (`ADJ99_EXTERNAL_DIR` / `E2_EXTERNAL_DIR`) and exit with a clear message when it is absent.

Broader follow-up to the ADJ87 2-item pilot: 10 real `cais/hle` items (text-only, exactMatch;
2 web-groundable, 2 lookup, 6 pure-reasoning), 6 arms `{Haiku,Opus} × {plain, framework-closed-
book, framework+spider+CAS}`, blind Opus defensibility adjudicator + accuracy vs gold. Then a
focused byte-provenance coverage-gate experiment on one item (E). All run artifacts saved
(aggregate results (per-item result files removed, see note above)) for
later adversarial-config testing.

## 1. Scorecard (10 items)
| arm | mean defensibility | correct | partial | wrong |
|---|---|---|---|---|
| **fwSpider:opus** | **0.87** | 5 | 2 | 3 |
| fwClosed:opus | 0.81 | 4 | 1 | 5 |
| fwSpider:haiku | 0.52 | 0 | 1 | 9 |
| plain:opus | 0.42 | 5 | 1 | 4 |
| fwClosed:haiku | 0.42 | 0 | 0 | 10 |
| plain:haiku | 0.29 | 1 | 0 | 9 |

## 2. What holds at N=10 (vs the 2-item pilot)
- **Defensibility — robust ~2× win for BOTH models:** Opus 0.42→0.81–0.87, Haiku 0.29→0.42–0.52.
  The two **bare** arms are the *least* defensible. Clearest, most repeatable result.
- **Thesis (a) — framework-Haiku vs plain-Opus: a TIE at N=10**, not the blowout the pilot
  showed (fw-Haiku 0.42–0.52 ≈ plain-Opus 0.42). Honest correction: the pilot overstated it.
  Still significant given the **cost delta** — a cheap model made as auditable as the frontier.
- **Thesis (b) — Opus+spider vs plain-Opus: decisive on defensibility (0.87 vs 0.42), a TIE on
  accuracy (5=5)** on this set, because **6/10 are pure-reasoning** items where the spider has
  nothing to retrieve. The accuracy lift is specific to *recall-gappable* questions.

## 3. Why Haiku's accuracy didn't rise (failure-mode taxonomy)
- **Capability floor (5/10):** graduate derivations with no source to retrieve (five items,
  including E). Framework can't manufacture reasoning.
- **Traded accuracy for honesty (2/10):** two items where bare-Haiku guessed wrong and framework-
  Haiku *refused* (too few grounded sources). Defensibility up, accuracy flat.
- **Retrieval-depth, NOT synthesis (item K):** Haiku's spider grounded 4/4 sources that all
  pointed at a famous but wrong source; Opus's spider reached the right one. Haiku reasoned
  correctly over *incomplete* facts. (Corrects an earlier mischaracterization: it was a retrieval
  gap, not a synthesis gap.)
- **Framework BROKE a correct answer (one item):** plain-Haiku got it right; both framework
  arms got it wrong. Over-decomposition derailed a correct one-shot intuition.

## 4. Byte-provenance coverage gate on item E — the headline experiment
On item E every Haiku arm silently **dropped one of the given inputs**, which made the answer
roughly four orders of magnitude wrong. A dropped input is a **byte-provenance violation** (the
input-coverage half of the invariant), which the HLE pipeline never enforced on the decomposition.
We built a recursive coverage gate (Haiku only; no hints, answer never shown to the solver):

- **v1 (mention-based audit): GAMED.** Haiku listed the input as a fact *and* a second fact saying
  it was not needed, then computed without it. The audit saw it "mentioned", so the adversarial
  discard-check never fired. Still wrong. *Letter satisfied, spirit violated: the same laundering
  pattern as ADJ86 inferred slots / ADJ87 fabrication.*
- **v2 (tightened to LOAD-BEARING use): WORKED.** The use-audit flagged the dropped input (its
  value never entered the answer computation). Haiku-as-solver chose to discard it;
  **Haiku-as-skeptic (the adversarial check) reversed that**, ruling the discard **INVALID**.
  Forced to make the input load-bearing, Haiku rebuilt the correct model.

**Result:** from about four orders of magnitude wrong to about 14% off: right order, right
dominant term, right model. Still *exact-match incorrect*; the residual is a **localized,
auditable** slip, not a silent omission.

**Interpretation (the thesis in one run):** the discipline added no knowledge and tipped no
hand; it *surfaced knowledge Haiku already had*. The **same model** that dismissed the input as
solver derived exactly why it is dispositive as skeptic. Byte-provenance accounting forced the
application of latent reasoning, converting a *silent catastrophic omission* into a
*near-correct, fully-auditable derivation with one traceable residual error*.

**Honest boundary:** byte-provenance forces the right *model*; it can't guarantee flawless
*execution* of the resulting algebra. The next lever is a coverage gate on the derivation
itself to close the last gap.

## 5. Next
- Apply the byte-provenance-everywhere discipline to **Opus failures** (does forcing
  input/derivation coverage fix the items Opus gets wrong, as it nearly did for Haiku here?).
- A real recursive retrieval loop (the HLE spider is single-level) for the retrieval-depth
  misses (items K and I).
- Derivation-coverage gate to take item E from 14%-off to exact.
