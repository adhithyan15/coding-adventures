---
category: Testing & coverage
---

# Callgrind cost rows may omit every zero event counter

The independent receipt-profile audit initially required two position columns
plus at least one counter in each instruction row. It rejected a valid `* 0`
row: Callgrind omits trailing zero counters, including all of them. The raw
profiles were valid; the audit parser was too strict.

Treat missing event columns as zero after checking the declared position/event
schema. Keep call-arc inclusive rows separate from exclusive instruction rows,
and resolve function names defined first by either `fn` or `cfn`. Retain function
identifiers as well as names so duplicate display names cannot overwrite counts.
The corrected audit independently summed exclusive guest instruction references
to every raw total across all 68 profiles and reconstructed the fixed-count
slopes and exact repeats. These remain simulator counts, not hardware latency.
