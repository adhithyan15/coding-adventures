# ADJ67 — Does the Grounding Discipline Help? (blind HLE head-to-head + weak-model ladder)

> **Status (2026-06-04):** Two experiments, reported honestly — including where the
> framework *didn't* help. (1) Blind, closed-book, externally-verified head-to-head of
> plain Claude vs a grounding-discipline agent on real **Humanity's Last Exam** questions.
> (2) A weak-local-model **atomic-feed ladder** (Haiku → Gemma → 0.5B) showing what lifts a
> small model and where the floor is. Result: the framework is **not uniformly better** —
> it wins on one failure class, ties (loses on cleanliness) on another, and the atomic+
> grounded harness can reduce a hard HLE step to rule-applications a 9.6 GB local model
> performs correctly. Artifacts:
> [`pipeline/ollama_atomic.py`](data/adj57/pipeline/ollama_atomic.py),
> [`pipeline/ollama_hle_chem.py`](data/adj57/pipeline/ollama_hle_chem.py),
> [`pipeline/atomic_haiku.workflow.js`](data/adj57/pipeline/atomic_haiku.workflow.js),
> `hle-headtohead.json` (removed 2026-12; item text not redistributable).

## 1. The blind HLE head-to-head

Each question was sourced from a public source with an **independently-verified** answer
(not the gated benchmark key) held aside. Two **blind, closed-book** Claude subagents per
question — **Arm A** plain one-shot; **Arm B** the grounding discipline (cover every
token/condition, ground each step, flag what it cannot ground, calibrated answer). This
isolates the *reasoning/grounding discipline itself* — no retrieval advantage.

### Round 1 — Classics (inscription translation): **framework win**

Item text, gold answers and the per-run traces for this HLE item were removed 2026-12 because the source dataset's terms do not permit redistribution; re-fetch by ID from the official release to reproduce (this item's official ID was not recorded; see BENCHMARK-CONTENT-POLICY).

Outcome only: Arm A (plain) committed a wrong literal reading by pattern-matching a familiar
formula and dropping a required relationship; Arm B (framework) was forced by the **coverage
rule** to stop on the one ungroundable token, surfaced the right reading and named the exact
uncertainty (~60%). Both *knew* the source; this is a **reasoning-faithfulness / commitment**
win, not a knowledge win.

### Round 2 — Chemistry (pericyclic cascade): **tie; plain was cleaner**

Outcome only: both arms reached the correct final answer. The framework's **derive-from-rules**
discipline *over-formalized*: the Woodward-Hoffmann rule gives con/dis from an electron count
but does **not** determine the cascade *order*, which needs holistic structural recall. Arm B
was right but messier, while correctly localizing the non-rule-derivable part.

**Honest tally across the two: 1 win, 1 tie (plain cleaner). The framework helps when the
failure is "pattern-match and drop a detail"; it can hurt when the answer needs holistic
recall the rules underdetermine.**

## 2. The weak-model arm — and a real HLE answer from a local model

Fed the **same chemistry question atomically + grounded** to a local ~Gemma-class model
(`ollama_hle_chem.py`, removed 2026-12 with the item text): the framework's
decomposition supplied, per step, the π-electron count + the W-H rule (a stand-in for
spider/CAS grounding from the Nicolaou literature); Gemma did **only** the local
rule-application. Result: **correct** — the answer
frontier-Opus-framework got *tangled* on.

> The step *order* — the structural fact Opus slipped on — is exactly what the grounded
> decomposition hands over. A weak model doing only rule-application **cannot** make that
> error. **Honest boundary:** the intelligence is in the framework's grounded decomposition,
> not the weak model; a fully autonomous result needs the spider to ground the counts/order
> from sources (documented, but not run for this item).

## 3. The atomic-feed ladder (and the floor)

On a marine-forensics trap case (gray-seal wounds; truth = propeller; trap = shark exposure
prior), with **blind controls**:

| model | blind (no framework) | atomic from memory | atomic + grounded |
|---|---|---|---|
| Haiku | propeller ✓ | propeller ✓ | — |
| Gemma | "gear or vessel" (not trapped, vague) | net ✗ (shark suppressed) | **propeller ✓** |
| Qwen 0.5B | **shark ✗ (trapped)** | degenerate | degenerate — **below floor** |

Findings:
- **Atomic decomposition (structural)** defeats the holistic exposure-prior trap even at
  0.5B — "sharks feed here" becomes one vote of seven.
- **Grounded per-atom criteria (knowledge)** fix a mid-size model's wrong domain knowledge
  (Gemma net→propeller). *Both* ingredients are needed; neither alone suffices for Gemma.
- There is a **capability floor**: a 0.5B model emits non-discriminating verdicts even with
  criteria, and the harness would otherwise **launder them into a confident wrong answer**.
  The **discrimination gate** ([`ollama_atomic.py`](data/adj57/pipeline/ollama_atomic.py))
  detects ~zero-variance verdicts and refuses — the analog of ADJ65's "margin rests on
  assumed weights," one level down.
- The aggregate is **robust to a single noisy atom** (errors stay independent and small),
  unlike one holistic leap.

## 4. Honest conclusions

- **n = 2** HLE questions — anecdote, not a measurement; both are public, likely-contaminated
  samples.
- The framework is **not uniformly better**. Its win is in the reasoning-faithfulness /
  commitment / calibration lane (and, open-book, the retrieval lane via the spider — not
  tested here). It does **not** create knowledge a closed-book model lacks, and it can
  over-formalize.
- The atomic+grounded harness genuinely lets a weak local model compose a correct hard-HLE
  answer — *because the framework supplies the grounded structure*, which is the thesis,
  stated honestly.
- A real number requires the **screening harness**: many HLE items, scoring committed-answer
  correctness **and** calibration, plain vs framework, ideally less-contaminated items. That
  is the next build.
