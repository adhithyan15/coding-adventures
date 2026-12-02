### Remove unpublishable benchmark item text and add a CI guard

- Removed Humanity's Last Exam item text, gold answers and per-item traces
  (and MedQA judge payloads) from `code/specs/data`; kept aggregates, analysis
  code and findings, with removal notes. Scripts now read removed inputs from
  `ADJ99_EXTERNAL_DIR` / `E2_EXTERNAL_DIR` and fail clearly when absent.
- Added `code/specs/data/BENCHMARK-CONTENT-POLICY.md` and
  `code/scripts/benchmark_content_guard.py` (hashed-shingle detector + tests),
  wired into the metadata CI job.
- Removed the PMC12750962 and PMC12914605 case prose and ground-truth summaries (adj51), whose licence could not be verified, and redacted their verbatim excerpts in adj51 and adj52. The guard now forbids those paths and their text, and exempts its own test fixtures from the repository scan.
