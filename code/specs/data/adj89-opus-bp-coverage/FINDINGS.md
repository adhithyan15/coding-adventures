# ADJ89 — byte provenance on Opus: input-coverage → synthesis-coverage → inference-support (the core)

> **Item text removed 2026-12** because the source dataset's terms do not permit redistribution; re-fetch by ID from the official release to reproduce. Removed here: raw per-item run files and item/gold text. Aggregates, analysis code and our own findings are kept. See `code/specs/data/BENCHMARK-CONTENT-POLICY.md`. Scripts that need the removed files read them from the directory named by an environment variable (`ADJ99_EXTERNAL_DIR` / `E2_EXTERNAL_DIR`) and exit with a clear message when it is absent.

Extends the ADJ88 coverage-gate experiment (item E) from Haiku to **Opus**, then chases the
failure through three gate layers until it's fixed. Item E is a reasoning-over-givens problem whose
exact answer needs a self-consistent solve, not a shortcut approximation (item text and gold
removed 2026-12). All-Opus; no hints; the answer is never shown to the solver.

## Baseline: plain-Opus is wrong AND wildly variable
Across runs, plain-Opus produced five different wrong answers spanning several orders of
magnitude, and once the right one. So a single plain-vs-gated comparison is noisy; we sampled.

## Layer 1 — input-coverage gate (ADJ88's tightened gate): NO-OP for Opus
The input gate catches **dropped inputs** (Haiku dropped one). Opus doesn't drop inputs, so the
use-audit ran 1 iteration with `unaccounted: []` and changed nothing: plain-Opus and input-gated-
Opus gave the same wrong answer. *The input gate is a Haiku-class fix; Opus's error lives
deeper.* (`bp_coverage_opus`)

## Layer 2 — synthesis-coverage gate: GAMED (the laundering recursed)
Made synthesis a chain of steps, each declaring which facts it consumes; required every IR fact
to be consumed or justified-discarded. It **passed** (all 12 facts consumed, `unused: []`) yet
gave the same wrong answer. Why: the decomposition **laundered the bad approximation into a
consumed fact** (asserted with a false reason), and **no constraint fact was in the IR at all**.
Coverage checks that every fact is *used*, not that every fact is *valid*. The discard of the
constraint hid inside an asserted fact. (`bp_synthesis_gate_opus`)

## Layer 3 — inference-support check (ADJ61 core): THE FIX (0/3 → 2/3)
Adversarially check **every inference for SUPPORT** — given the givens + other facts, does it
follow, or is it an unsupported approximation / an assumption the givens rule out / a
contradiction? (default UNSUPPORTED). Drop/correct the unsupported, re-derive, then solve.

| sample | plain-Opus | support-gated-Opus |
|---|---|---|
| 1 | wrong | wrong (loop oscillated) |
| 2 | wrong | **correct** |
| 3 | wrong | **correct** |

**plain 0/3 → support-gated 2/3.** The auditor flagged exactly the laundered-approximation error:
an assumption the givens themselves contradict. This is the **positive** check (is the
assertion supported?) that no coverage/discard gate could do, because the fact was *asserted*,
not *dropped*. (`bp_inference_support_opus`)

## The synthesis (what the whole arc was circling back to)
The complete byte-provenance contract, validated empirically: at **every layer**, every inference
must **(1)** cite its supporting bytes/facts, **(2)** survive an adversarial check that the cited
support actually entails it, and **(3)** account for what it discards. We over-built (3)
(coverage / discard-policing) and under-built (2); **(2) — adversarial support of every
inference (the ADJ61 justification gate) — is the load-bearing piece**, and it's what moved Opus
from 0/3 to 2/3 on the exact failure that beat the coverage gates. Coverage is the necessary
negative-space half; inference-support is the positive half that catches *asserted-but-wrong*
reasoning, which is where models relocate the error each time a coverage seam is closed.

The recurring pattern across ADJ86→89: **each gate catches the previous laundering; the model
relocates the discard to the next un-inspected place** (mention → inferred-slot → consumed
approximation-fact). Only checking *support of every assertion* closes the relocation, because it
inspects what the model claimed rather than only what it omitted.

## Honest caveats
- **1/3 still failed — the support loop oscillated.** Sample 1's auditor flip-flopped between
  rounds, so the model declared the problem underdetermined and fell back to a wrong answer. The
  loop needs convergence control, and a genuinely-missing standard constant can destabilize it.
- **Re-derivation can inject new errors** — sample 1 introduced an arithmetic slip; the auditor
  caught it, but it shows the loop is fragile.
- **Grading is noisy on this item** — one per-sample grader could not reproduce the reference
  and called it "questionable" (the rigorous solve does reproduce it). N=3 is directional.

## Next
- **Convergence control** on the support loop: stop re-reasoning once the auditor flip-flops;
  treat a genuinely-missing standard constant as an explicitly surfaced assumption, not a destabilizer.
- Scale the support-check to a batch of Opus failures (its exact failure set is in ADJ88's
  `hle_run10_results.json`) with several samples per item.
