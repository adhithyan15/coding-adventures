---
category: Testing & coverage
---

# Re-analysing a finished benchmark run must not write into the run directory

What went wrong: the BVM20 `analyze.py` always wrote `summary.json` into the run
directory, even when given an explicit output path for the markdown. Re-checking
the 2026-12-27 pilot with a later analyzer, whose oracle had changed (`toggle`
went from 1,000 writes to 500), overwrote the pilot's own summary with one that
reported every `toggle` trial as a mismatch. The raw traces were untouched, so
it was recoverable: the summary was regenerated with the analyzer from the
pilot's commit (4eb80ccfcb7), and its `summary.md` came out byte-identical to
the original.

The fix: with an explicit output, `analyze.py` now writes both the markdown and
the JSON there, and a run directory's summary is written only by the run itself.

What to do differently:

- Treat a finished run directory as read-only evidence. Any later tool writes
  elsewhere, and nothing defaults to writing inside it.
- A run is reproduced with the analyzer of its own commit, not the current one,
  once workloads or the oracle can change between commits. Record the commit in
  the run (`meta.json`, `environment.txt`) so that is always possible.
- Before re-running anything over old evidence, hash it (`shasum` the summary
  files) and check the hash afterwards.

