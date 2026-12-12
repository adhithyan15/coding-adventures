---
category: Ruby
---

# A Rake TestTask may parse a separated test filter as a path

A targeted mutant run passed `TESTOPTS=--name <method>` through Rake as a
split argument. This version of `Rake::TestTask` treated the method name as a
test file path and exited before loading the test, so the output did not
qualify the mutant.

For a single public Minitest case, use the test runner directly with its `-n`
selector, or verify the exact Rake task command line before relying on
`TESTOPTS`. Keep a harness/setup failure distinct from a semantic mutant
result, and retain the raw failed attempt.
