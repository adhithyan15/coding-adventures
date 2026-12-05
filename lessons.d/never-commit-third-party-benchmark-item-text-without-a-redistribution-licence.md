---
category: Repo policy / workflow reminders
---

# Never commit third-party benchmark item text without a redistribution licence

Experiment runs on public benchmarks (notably Humanity's Last Exam, whose
owners ask that items never enter training corpora) were committed with the
raw item text, gold answers and per-item model traces. A public repository is
a training corpus, so that content had to be removed (it remains in git
history; rewriting history is a separate owner decision).

Do instead: commit item IDs, hashes and our own measurements; keep item text
in an external directory named by an environment variable, and make scripts
fail loudly when it is absent. Check each dataset's licence before committing
any item text (see `code/specs/data/BENCHMARK-CONTENT-POLICY.md`).
`code/scripts/benchmark_content_guard.py` runs in CI and fails if known item
text (matched by hashed shingles, never stored as text) or a forbidden path
reappears. Add new banned datasets with `--generate`.
