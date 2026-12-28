---
category: Security boundaries
---

# Qualify pure language facades with the capability analyzer before release

The initial safex-lang BUILD ran tests but omitted its package capability scan.
A dependency-boundary scan during the stdlib extraction found unanalysable
attribute/path splices in its diagnostic-code macro, a module binding named
`print` classified as stdout, and an inclusion boolean mistaken for a forwarded
include-family macro. Functional tests and static security review did not
exercise those analyzer paths.

Run the analyzer before tests in both platform BUILD files. Keep code registries
literal and inspectable, preserve public formatter APIs through explicit module
bindings, and do not add a host capability to silence a pure-code name finding.
Record dependency-analysis coverage separately: a local package pass does not
analyze the dependencies automatically. Keep a discovered release blocker in
draft while preparing, testing and reviewing one batched correction.
