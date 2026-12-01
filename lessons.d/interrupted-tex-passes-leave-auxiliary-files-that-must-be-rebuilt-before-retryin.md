---
category: Testing & coverage
---

# Interrupted TeX passes leave auxiliary files that must be rebuilt before retrying

While splitting the local Books validation across CPU workers, I interrupted a
Bengali pass before TeX closed its auxiliary files. The next production-driver
run failed while scanning a truncated `\@newl@bel`; that was interrupted build
state, not a source or policy failure.

Prefer switching workers between completed books. Before retrying an
interrupted book, preserve its diagnostic log and move only verified untracked,
regenerable auxiliary output aside. Do not move authored TeX or claim that a
failed retry validates the source. Record the clean retry and require the
combined strict manifests to cover every intended track exactly once. Never
apply this local-process optimization by cancelling CI runs.
