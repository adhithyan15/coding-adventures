# ADJ97 — does Haiku self-auditing its own trail raise accuracy? No (auditability ≠ self-repair)

> **Item text removed 2026-12** because the source dataset's terms do not permit redistribution; re-fetch by ID from the official release to reproduce. Removed here: raw per-item run files and item/gold text. Aggregates, analysis code and our own findings are kept. See `code/specs/data/BENCHMARK-CONTENT-POLICY.md`. Scripts that need the removed files read them from the directory named by an environment variable (`ADJ99_EXTERNAL_DIR` / `E2_EXTERNAL_DIR`) and exit with a clear message when it is absent.

Natural payoff of ADJ96 (which showed the framework trail makes Haiku's errors *locatable* by an
external Opus auditor, 5/5). Question: can Haiku find and fix its *own* errors by walking its own
trail before finalizing? Per item (6 reasoning-bound items, known errors), 3 arms sharing one
Haiku-built CAS: **base** (no self-audit), **self-audit** (Haiku reviews+revises its own chain,
iterating until it stops finding errors), **opus-audit** (Opus reviews+revises the *same* Haiku trail
= ceiling). Deterministic grading; gold never shown to any solver/auditor.

## Result — self-audit did NOT raise accuracy
| item | base | self-audit (Haiku) | opus-audit (ceiling) |
|---|---|---|---|
| A | wrong | wrong, **0 iters, found nothing** | wrong (answer changed) |
| B | wrong | wrong, **0 iters, found nothing** | wrong (0 iters) |
| E | wrong | wrong, **0 iters, found nothing** | wrong (*derived a better answer, then rejected it*) |
| C | wrong | partial (3 iters) | **correct** (fixed, 1 iter) |
| D | partial | **wrong, regressed** (3 iters) | wrong (regressed, 3 iters) |
| F | correct | correct, left alone | correct, left alone |

(Items lettered as in ADJ96; item text, gold and model answers removed 2026-12 under the benchmark
content policy.)

**Self-audit net: 0→0 correct, plus one regression (item D). Opus ceiling: 0→1 (item C), with two
regressions/churns (D, E).**

## Three findings
1. **Haiku is largely blind to its own errors.** On 3 of 5 wrong items (A, B, E) the
   self-audit ran **0 iterations — reviewed its own chain and found nothing wrong.** It could not
   see its own dropped inputs, false premises, or broken modelling choices.
2. **When it engages, it over-corrects.** On item D, deep self-scrutiny (3 iters) **regressed** a
   partly correct answer into a wrong one. On item C it found the right structure but muddled the
   final answer instead of committing to it.
3. **It does not falsely correct a *right* answer** (item F: left alone). So it is neutral-to-
   negative, not pure damage.

## The pivotal contrast — self-audit ≠ external audit
ADJ96's auditor caught **5/5**; ADJ97 self-audit catches ≈0 and regresses one. The only difference is
**stance**: ADJ96 = a *dedicated skeptical review of someone else's work*; ADJ97 = *"double-check your
own work."* That framing is dramatically weaker — and weaker *even for Opus*: the ceiling fixed only
**1/5** (vs 5/5 in ADJ96), regressed item D, and on item E **Opus derived the correct answer and
then rationalized back to the wrong one.** A model auditing its own reasoning *defends* it; a
model auditing a foreign trail *attacks* it. (Consistent with the whole byte-provenance line: the
ADVERSARIAL, EXTERNAL skeptic is what works — ADJ91 grounded adversarial read, ADJ96 external auditor.)

## Architectural lesson
The audit trail's value is enabling an **independent adversarial auditor** (a separate agent or a
human) to catch errors — **not self-repair**. Do NOT ask the cheap model to double-check itself (it
rationalizes and over-corrects). Route the auditable trail to a separate skeptic. The 5/5 lives in
external audit; self-review gets ≈0. For a correction loop, the auditor must be a *different* role/
instance in adversarial framing — ideally one that does not "own" the reasoning it is checking.

## Honest caveats
- N=6, single run/arm. Directional. Deterministic grading; item F's gold is itself wrong
  (Haiku's answer is correct) so only 5/6 had a real error to fix.
- The self-audit prompt ("double-check your own work, be honest") is one framing; a more adversarial
  self-prompt might do better, but the ADJ96-vs-ADJ97 gap (external vs self) is large and the
  Opus-ceiling underperformance in the self-revision framing corroborates that stance, not capability,
  is the lever.

## Next
- Test a **separate-instance adversarial auditor** in a correction loop (fresh agent, skeptic framing,
  does not own the chain) — the ADJ96 stance applied to *fix*, not just *localize* — and measure
  accuracy lift without the self-rationalization penalty.
