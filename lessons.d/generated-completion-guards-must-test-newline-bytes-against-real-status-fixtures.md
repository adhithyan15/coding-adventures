---
category: Testing & coverage
---

# Generated completion guards must test newline bytes against real status fixtures

The first generated v2 artifact-completion guard compared exit records with a
literal backslash-n instead of an LF byte. Static AST inspection caught the
escape error before any postprocessor ran; valid `0` + LF records would have
been rejected. Model/data generation and active training were unaffected.

Move completion verification into one hash-bound adapter and test actual bytes,
not just rendered source. Positive controls now read real completed preparation
receipts. Isolated fixtures reject nonzero/missing exit status, literal escaped
newlines, changed receipts, wrong roles/paths/commands, duplicate dependencies,
unapproved launchers and oversized records. Inject process/clock callbacks for
failure controls instead of changing imported globals. A successful exit record
must come after the supervisor finishes resource/log writes; PID disappearance
alone is neither success nor proof that the logs are complete.
