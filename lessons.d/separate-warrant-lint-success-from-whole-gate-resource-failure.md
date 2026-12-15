---
category: Testing & coverage
---

# Separate Warrant lint success from whole-gate resource failure

Warrant64 and Warrant65 show why functional-stage status and whole-gate status
must be recorded as separate claims. Both controllers recorded their intended
red/green stages as completed, but their aggregate lint stages failed.
Warrant64 reported source lint findings and the controller exited `1`.
Warrant65's lint subprocess exited `-6` and preserved stderr saying
`memory allocation of 2072 bytes failed`; its controller also failed overall.
The Warrant64 source findings and Warrant65 child-resource failure are
distinct records. Allocation failure alone does not establish a source defect,
and neither failed attempt may be discarded.

The bounded Warrant66 follow-up retained the same sealed inputs and split the
exact changed-file Ruff checks into guardian, probe, and provenance-test jobs.
Each returned `0`, emitted `[]`, and had empty stderr, with terminal ECHILD
recorded per job. That is a scoped lint observation, not a whole-gate or
qualification result. Preserve the failed result, journals, snapshots, and
resource record alongside the successful scoped result.
