---
category: Testing & coverage
---

# Timing labels must match the actual clock sampling boundaries

A receipt experiment labeled a 52.49 second sum as native process time. Its
runner started the clock before launching each child and sampled the endpoint
after reading, parsing and grouping the child's rows. The actual value was
run-stage wall time, including that bookkeeping. Independent review caught the
label before the held evidence was pushed.

Match a measurement label to both clock sampling boundaries. Record child
launch/wait time separately from full run-stage time when both matter. The
native per-call elapsed-nanosecond rows were unaffected, so no rerun or data
replacement was needed; the reports, inert report recipe and manifest hashes
were corrected. Preserve the original producer and raw rows as provenance.

The correction itself first assumed the inert report recipe contained the same
constant sentence as the rendered report. It instead concatenated a formatted
sum, so the guarded replacement stopped after two documents changed. Inspect
the exact recipe, finish the intended edits, and recheck every manifest entry
before staging; do not infer a completed multi-file edit from a partial script.
