---
category: Testing & coverage
---

# Baseline output runs execute callbacks and change counters

A TF01 preterminal-hook test generated its expected bytes by running the same
suite, then asserted that the hook saw exactly two body executions. The baseline
run had already incremented the shared counter, so the correct hook run observed
four. Keep baseline-output and measured-run state separate, or reset the counter
between them; helper runs execute the real callbacks.
