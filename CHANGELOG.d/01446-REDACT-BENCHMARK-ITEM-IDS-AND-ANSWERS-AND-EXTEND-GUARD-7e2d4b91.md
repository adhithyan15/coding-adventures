### Redact leftover benchmark item-level content and extend the guard

- Redacted what the hashed-shingle guard could not see: item IDs, gold and
  model answers, and per-item descriptions in the e2-correctability and
  adj87-adj99 findings. Items are now lettered; counts and rates, which carry
  the findings, are kept. Per-item result grids are keyed by a one-way hash.
- Stripped per-item auditor prose from the e2 localization results and removed
  the superseded pilot copy. `aggregate.py` writes hashed item keys.
- `benchmark_content_guard.py` now flags HLE-style item IDs (24-hex ObjectIds,
  or 10-23 hex ObjectId-prefixed runs under `data/adj<N>*`, `data/e2-*`,
  `data/*hle*`, `*humanity*`, `*last-exam*`). every 24-hex ID fails in those directories, and elsewhere only on a line with an item word (answer, gold, question, hle, humanity, benchmark, item_id, exam);
  exemptions live only in `code/scripts/benchmark_guard_allowlist.txt` (exact
  paths with reasons, missing files refused). Oversize or unreadable files now
  fail the run, self-exemption is by exact path, and the scan is linear. `BENCHMARK-CONTENT-POLICY.md` no longer permits item IDs in
  those directories.
