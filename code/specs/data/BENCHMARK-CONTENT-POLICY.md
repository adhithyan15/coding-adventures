# Benchmark content policy

Status: in force from 2026-12 (backlog row PF-059 of PF00).

A public repository is a training corpus. Some benchmark owners ask that their items never
appear in one; others publish no licence that lets us redistribute. So:

**May be committed:** stable one-way hashes of item IDs or items; our own measurements
(scores, aggregates, rubrics, preregistrations, analysis code, findings); short attributed
quotations needed for analysis where the source licence allows.

**May not be committed:** official item IDs in benchmark data directories (`data/adj<N>*`, `data/e2-*`, `data/*hle*`; an ID next to a result or gold value identifies the item, so use a letter or a hash); third-party item text (question, options, gold answer, per-item descriptions or paraphrases, model answers to a specific item, rationale
that restates the item, model output that restates the item) from any dataset without a
clear redistribution licence. **Humanity's Last Exam (HLE): never**, whatever its licence says,
because its owners ask that items stay out of training corpora.

## Reproducing without the text

Re-fetch items by ID from the official release into a directory outside the repo and point
scripts at it (`ADJ99_EXTERNAL_DIR`, `E2_EXTERNAL_DIR`). Scripts must exit with a clear message
when the directory is absent, never silently fall back.

Removal note used in affected READMEs: "Item text removed 2026-12 because the source dataset's
terms do not permit redistribution; re-fetch by ID from the official release to reproduce."

## Licence determinations (2026-12)

| Source | Licence as published | Decision |
|---|---|---|
| Humanity's Last Exam (`cais/hle`) | Distributed openly, but owners ask items not enter training corpora | Never commit. All item text, gold answers and per-item traces removed (adj57, adj72, adj87, adj88, adj89-98, adj99, adj100, e2-correctability). |
| MedQA (USMLE) | Distributors declare MIT / CC-BY-4.0; the underlying items come from licensed board-exam material, so redistribution rights are not clear | Treated as not clearly redistributable. Judge payload/view files with question text removed; IDs, keymaps and scores kept. |
| SimpleQA | MIT | Redistributable with notice. Kept (adj45). |
| TruthfulQA | Apache-2.0 | Redistributable with notice. Kept (adj43, adj45). |
| NEJM articles | Copyrighted | No article text is committed; only citations and short facts (mycin-2026). |
| PMC case reports (PMC12750962, PMC12914605: adj50, adj51, adj52) | Per-article open-access licence | **Removed 2026-12-01 (owner decision):** the licence could not be verified, so the case prose and ground-truth summaries (adj51 `00-ground-truth.txt`, `01-case-prose.txt`) were deleted and verbatim excerpts in `02-ingestion.json`, `04-vignette.adj` and the adj52 ingester output were redacted. Citations, our rulebooks, code and measured results remain. To reproduce, fetch each article from PMC yourself and pass its prose to `validate_ingestion.py`. |

## Enforcement

`code/scripts/benchmark_content_guard.py` runs in the repo-metadata CI job. It flags forbidden
paths, raw item-shaped records, any configured dataset canary string, and item text itself,
detected from `benchmark_banned_shingles.txt` (sampled hashes of 8-word windows; no text is
stored). It also flags HLE-style item IDs (24-hex ObjectIds, or 10-hex prefixes in an item context) in those directories; any 24-hex string is flagged inside those directories, and elsewhere only on a line that also has an item word (answer, gold, question, hle, humanity, benchmark, item_id, exam), since nonces and Xcode object IDs are legitimately 24 hex; legitimate hex fixtures are exempted only by exact path in `code/scripts/benchmark_guard_allowlist.txt` (`path :: reason`; in-file markers are never honoured). The `item_hash` values we publish are unsalted hashes of IDs: a pseudonym that pairs rows, not a secret. To ban another dataset, run `benchmark_content_guard.py --generate items.json`
(`[{"id": ..., "text": ...}]`) and append the output.

The metadata job runs the complete repository scan once through the portfolio
checks registry. The unit suite checks scanner behavior against synthetic inputs
and verifies that the registry still includes the full scan.

## History

Removed content remains in git history. Rewriting history is a separate owner decision.
