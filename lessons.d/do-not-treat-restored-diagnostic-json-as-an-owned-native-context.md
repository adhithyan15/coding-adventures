---
category: Security boundaries
---

# Do not treat restored diagnostic JSON as an owned native context

The instrumented-build follow-up tried to compare JSON-restored diagnostics
through a helper whose contract accepts only owned in-memory native results.
JSON had changed tuple-valued projection fields into lists, so the helper
correctly refused that restored shape. Do not weaken its acceptance boundary
or interpret representation repair as receipt authentication.

For a local diagnostic comparison, re-admit retained raw bytes independently,
recompute their ELF projections, and normalize representations only for that
comparison. Keep restored descriptions unauthenticated and unqualified. Wait
for that check's actual successful completion before claiming inputs match;
the initial premature claim was corrected explicitly in the backlog.
