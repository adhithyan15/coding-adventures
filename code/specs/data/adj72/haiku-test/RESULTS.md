# ADJ72 — Haiku-as-worker test

> **Item text removed 2026-12** because the source dataset's terms do not permit redistribution; re-fetch by ID from the official release to reproduce. The per-item Haiku spider traces and the two question texts / gold answers were removed; only our outcome summary is kept. See `code/specs/data/BENCHMARK-CONTENT-POLICY.md`.

Can a small model (Haiku) run inside the byte-provenance + spider framework and beat its
own closed-book performance on hard HLE questions? Worker phases routed through Haiku
(Agent model=haiku); two questions with verified ground truth.

## Results

| question | Arm A: Haiku alone (closed-book) | Arm B: Haiku + framework (gate -> spider) |
|---|---|---|
| Inscription translation (web-groundable) | declined to give a reliable translation; fell into the filiation trap, confidence 0.15 | **correct and cited** - found the inscription's catalogue entry, contradicted the misparse |
| Anatomy count (PDF-bound primary source) | abstained: answer=null, exists=false, **confidence 0.0** | **UNDERDETERMINED** - found the right primary source but could not extract the 80-page PDF; **refused the contaminated value** that casual sources parrot |

## What worked

- **Haiku-as-worker runs the full pipeline end-to-end.** Closed-book gate -> (ungrounded) -> Haiku-driven open-book spider -> grounded answer. The mechanism works on a small model.
- **Inscription: clear lift, wrong -> right.** Haiku alone fell into the same trap as Opus and committed nothing; Haiku + framework found the entry on the open web, overturned the misparse, and produced the correct, cited translation - matching the Opus-driven run. Where the grounding is web-accessible, Haiku fully succeeds.
- **No confident-wrong answers, in either arm, on either question.** Bare frontier models confidently answered the anatomy question wrongly. Haiku + framework got the inscription **right** and, on the anatomy count, **honestly abstained**. The discipline degrades Haiku **gracefully to honest non-answer, never to confident fabrication.**

## What hit a ceiling (the honest part)

- **Anatomy count: Haiku found the right primary source but could not extract it.** Opus downloaded and text-extracted the full 80-page PDF to find the verbatim passage; Haiku identified the same source but couldn't pull the text, so it correctly landed at UNDERDETERMINED.
- **The capability gap is specifically document retrieval + extraction, not judgment.** Haiku's *judgment* was sound throughout: it identified the correct primary source, and it *refused* the contaminated value rather than laundering it (the discrimination gate working). What it lacked was the muscle to fetch-and-parse a large PDF.

## Architecture implication

The spider has a sub-step - fetch-and-extract a long primary document - that is the real capability floor for a small model, and it is **tool-shaped, not intelligence-shaped.** Pair Haiku with a deterministic PDF-fetch-and-extract tool (or route only that sub-step to a stronger model / the CAS cache from ADJ71) and Haiku would very likely clear the second question too.

## Bottom line

Yes - we got it working on Haiku. On the web-groundable question Haiku + framework went from wrong to correct-and-cited, matching the frontier-model run. On the PDF-bound question it degraded gracefully to an honest abstention rather than a wrong answer.
