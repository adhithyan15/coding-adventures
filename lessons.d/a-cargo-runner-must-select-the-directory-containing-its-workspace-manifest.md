---
category: Testing & coverage
---

# A Cargo runner must select the directory containing its workspace manifest

A focused test runner selected the repository checkout as its working directory,
but this repository's Rust workspace manifest lives under `code/packages/rust`.
Cargo stopped before compiling the package. That result was a setup failure,
not the intended tests-first failure, and its original log was retained.

Resolve the tracked workspace manifest before launching Cargo and explicitly
select its directory. Keep Git source checks rooted in the owned checkout.
Validate the expected compiler or semantic diagnostic before describing a run
as the intended red test; an unrelated manifest or discovery failure is not
evidence that the test detects the proposed change.
