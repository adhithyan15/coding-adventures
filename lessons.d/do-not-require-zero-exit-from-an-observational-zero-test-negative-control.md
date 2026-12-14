---
category: CI & GitHub Actions
---

# Do not require zero exit from an observational zero-test negative control

A source-projection harness removed one selected test file, correctly detected
its absence, then invoked the ordinary unittest discovery command to observe
the zero-test behavior. The observed invocation returned exit 5 with `Ran 0
tests` and `NO TESTS RAN`. Its generic zero-exit command helper stopped the
harness, leaving later negative controls incomplete despite positive parity
already having passed. This observation is not a claim about every Python
version or environment.

Keep the positive command runner strict. A separately reviewed negative-only
continuation may classify the explicitly allowed 0/5 result only with the
actual zero-test stream evidence, never as positive command success. Require
an independent selected-file inventory guard to reject the omission with its
exact diagnostic; an arbitrary command error is not a passing control.

Retain the original failed handler run and its completed positive evidence.
Bind a separately owned continuation to those exact hashes, restore each
mutation, and verify source state before combining results. Do not rerun all
positive workloads or rewrite the failed record to make the harness look green.
