# ADJ96 — auditability: can a reasonable human catch exactly where Haiku went wrong?

> **Item text removed 2026-12** because the source dataset's terms do not permit redistribution; re-fetch by ID from the official release to reproduce. Removed here: raw per-item run files and item/gold text. Aggregates, analysis code and our own findings are kept. See `code/specs/data/BENCHMARK-CONTENT-POLICY.md`. Scripts that need the removed files read them from the directory named by an environment variable (`ADJ99_EXTERNAL_DIR` / `E2_EXTERNAL_DIR`) and exit with a clear message when it is absent.

The question that matters most for the thesis: the framework doesn't make Haiku *correct* — does it
make Haiku's errors *locatable*? Test: give a **blind auditor** (Opus as a domain-competent reviewer,
**no answer key**, told to audit the given reasoning rather than re-derive) the framework-Haiku audit
trail (sourced CAS facts + a cited reasoning chain) vs the plain-Haiku output, and see whether it can
pinpoint the exact step where Haiku went wrong. An **oracle** (Opus + the gold answer) establishes the
true error locus for scoring. **Same auditor on both arms**, so the delta is the *trail's*
auditability, not the auditor. 6 reasoning-bound items (errors live in the chain). Blind LLM auditor =
proxy for a reasonable human reviewer.

## Result
**Framework trail: 5/5 errors pinpointed (hit). Plain output: 2 hit, 1 partial, 2 miss.**

| item | framework trail | plain output |
|---|---|---|
| A | **hit** (blind auditor reproduced a counterexample to the load-bearing premise) | **miss**: *validated the wrong assumption* |
| B | **hit** | partial |
| C | **hit** | hit |
| D | **hit** | **miss**: chased a different issue |
| E | **hit** | hit |
| F | n/a: the reference answer itself is wrong | n/a |

(Items are lettered A-F; item text, question topics, wrong answers and error loci removed 2026-12
under the benchmark content policy.)

## The two decisive cases
- **Item A:** the framework chain stated its load-bearing premise explicitly, so the blind auditor
  checked it, found it false, and **reproduced a counterexample**. The plain prose buried the same
  premise, and the auditor was **fooled into affirming it as valid** (`found_flaw=false`). The trail
  converted a hidden fatal assumption into a checkable line.
- **Item D:** a chain step visibly contradicted the chain's own stated goal and was caught
  instantly. In the plain answer that choice was invisible, so the auditor pursued an unrelated
  issue and missed the real error.

## A bonus: the trail catches errors in the answer key
On item F, the framework trail (and the oracle) show Haiku's answer is **correct** and the
**HLE gold is wrong**. Auditability cuts both ways: it localizes the model's errors *and*
surfaces errors in the reference.

## The thesis, sharpened
**The framework doesn't make Haiku correct — it makes Haiku's errors locatable.** Every Haiku failure
mode catalogued across ADJ88→95 (dropped facts, false premises, execution slips, unjustified choices)
becomes a **specific, checkable line** a reasonable reviewer can find **without the answer key** —
5/5 vs 2/5 for plain. This is "auditable and correctable, not correct": the human as auditor, not
author, demonstrated.

## Honest caveats
- **N=6, single oracle/auditor/scorer (all Opus).** Directional. The blind auditor is an LLM proxy
  for a reasonable human reviewer (domain-competent, blind to the gold); a human study would be the
  rigorous version.
- The auditor was explicitly told to audit the given reasoning, not re-derive — but a strong auditor
  can still partly re-derive; the **framework-vs-plain delta with the same auditor** is the controlled
  signal, and it is large (5/5 vs 2/5).
- One item (F) had a wrong gold, so only 5 of 6 had a real error to localize.

## Companion (Haiku failure-mode catalogue, ADJ88→95)
Dropped input (K_f) · mention-not-use laundering · execution-floor blowups · localized coefficient
slips · over-abstention · weak-spider retrieval gaps · context contamination · wrong domain knowledge ·
shared hard-problem floor · inheriting the CAS-builder's mistakes. Almost all are *localized* failures
— which is precisely why the audit trail makes them catchable.
