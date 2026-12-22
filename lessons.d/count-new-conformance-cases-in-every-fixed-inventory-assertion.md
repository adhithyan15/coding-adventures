---
category: Testing & coverage
---

# Count new conformance cases in every fixed inventory assertion

The shared catalog source-input fixture validated successfully, but the full
conformance runner suite failed at two unchanged case-count expectations:
CorpusTests and CommandLineTests still expected 209 while the corpus had 210.
The sync tool updated boundary-derived counts and pins; it does not own the
number of independently added cases.

Read all remaining inventory assertions and update only the actual changed
case/file totals, preserving non-execution and not-run conformance status.
Rerun the entire suite, not just the standalone validator that already passed.
A valid corpus is not a successful adapter/native execution or qualified release.
