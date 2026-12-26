---
category: Repo policy / workflow reminders
---

# Assert exact wrapped documentation text with named invariants

A read-only warehouse design audit searched for the paraphrase "before buffering"
in a specification that says "during transport admission", and searched for
"native ownership" across an actual newline. Its unnamed assertion failed while
source identities and the transport rule were unchanged. An initial correction
also incorrectly assumed there was only one unmatched phrase; the observed list
had two. Both stops are private workflow errors, not product or runtime failures.

Use the actual committed bytes for mechanical documentation assertions and attach
the invariant name to every failure. Inspect the entire observed failure list
before correcting it. Preserve initial stops and scripts; do not normalize prose
into a security verdict. The three design paths remain unchanged. This private
CLI lesson awaits adoption by the next suitable scoped change.
