---
category: CI & GitHub Actions
---

# A CI gate must select every input a required check reads, or content-only PRs merge green and break main

`test_language_source_input_registry_covers_reviewed_repository_inputs` lists
`code/sites/blog/data`, `code/sites/products/data` (and `data/pages`) and
requires every file to be registered in `language-source-input-registry.json`.
The job that runs it is gated by `contracts-build-tool-conformance`, whose
paths in `code/specs/data/ci-gates.json` did not include those directories. A
blog-only PR (#21085 and others) therefore skipped the check, merged green with
an unregistered post, and turned main red for every later PR that did select
the job.

Fix: a lightweight step gate, `contracts-build-tool-source-registry`, selects
content-only diffs and runs just that one test inside `consumer-validation`
(the full job runs Gradle, Dart and Go and is too heavy per blog post). The
step requires "Ran 1 test" so a renamed test cannot pass with `-k` matching
nothing, and the roll-up treats a missing selector output as a failure.

Rule: when a required check reads a directory listing or file set, add that
set to the gate that selects the check, and give the gate a regression test
with a diff that touches only those files. Prefer a narrow gate over widening
a heavy job's selector.
