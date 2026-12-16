---
category: Testing & coverage
---

# A ledger column generated on one CPU architecture must not be checked on another

The Nib conformance ledger (`lang-aot/tests/nib_conformance`) was generated on a
Linux x86-64 host and held the `native` column to it on every Linux or macOS host.
The macOS CI runner is arm64. Its native backend refuses 21 programs that x86-64
compiles (#21688), so the ratchet reported 22 differences that had nothing to do
with the change under test.

Fix: a column whose result depends on the host's CPU architecture is checked only
on the architecture that generated it. Elsewhere it reports `not-run (<why>)`,
naming the tracking issue, and is not an always-required column.

Do differently: when a committed ledger comes from one host, list which host
properties each column depends on (OS, CPU architecture, toolchain). Gate the
check on all of them, not just the OS.
