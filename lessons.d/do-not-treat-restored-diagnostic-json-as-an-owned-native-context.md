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

VER35cf's helper-compatibility check hit the same representation distinction:
a saved JSON description contained lists while the live synthetic result still
contained tuples. Compare canonical serialized descriptions on both sides for
that API regression check; the complete description and nine refusal outcomes
then matched. This comparison is not native admission or an authenticated
receipt, and must not relax the owned native-role boundary.

The first private shell bundle lacked `set -e`, so its later authorized live
validation started after the failed descriptive assertion. Guard sequential
validation steps explicitly and inspect each exit before claiming success.
The corrected compatibility check passed before any live result was reported.
