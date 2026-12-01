---
category: Cross-platform & Windows BUILD_windows
---

# Record the first Windows cleanup uncertainty without probing again

An overflowed Windows test child reported `cleanup_complete=false`, but the
result did not identify which cleanup step first became uncertain. A short test
duration also did not prove that the child timed out or explain the refusal.

Record the first sticky cleanup-failure stage from the calls the supervisor
already makes. Keep any known exit or active-count facts bounded, and preserve
unknown values when they were not observed. Do not add another query, wait,
poll, member walk, or cleanup attempt to improve the message. Diagnostics must
not change overflow, cleanup credit, refusal, or the durable dirty fence; do not
claim an old failure's cause until native evidence establishes it.
