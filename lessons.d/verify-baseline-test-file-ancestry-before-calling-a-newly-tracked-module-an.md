---
category: Testing & coverage
---

# Verify baseline test file ancestry before calling a newly tracked module an orphan

A draft experiment report called `report_tests.rs` an inherited orphan based on
a previous review question and a compacted summary. Immutable tree inspection
showed the file did not exist in either main or the native control. It was added
by the experiment's test-first commit and wired by its later implementation
commit. The draft was corrected before its finishing commit or push.

Use `git ls-tree -r BASE` and inspect the file's adding commit plus module wiring
at each exact checkpoint. Distinguish an inherited unexecuted test from a new
test-first file waiting for wiring. Count tests only in a build that actually
included their module; never promote a reviewer question into an established
baseline fact. Preserve expected-red execution logs separately from source-only
test commits. The lessons helper requires its exact category name from the
catalog, here `Testing & coverage`.
