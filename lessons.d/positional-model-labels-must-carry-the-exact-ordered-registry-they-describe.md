---
category: Testing & coverage
---

# Positional model labels must carry the exact ordered registry they describe

The unreleased source-window router component stored boolean labels and frame
counts by position, but its metric function accepted a fresh expert-name tuple.
A same-length reordered or substituted tuple silently attributed gold to the
wrong expert. Ordinary correct-order tests and 100% coverage did not catch this;
independent security review did, before publication or model evaluation (#23885).

Bind the ordered registry to each target and require exact identity when scoring.
Exercise swapped, substituted and malformed registries as negative controls.
Bound tuple populations before allocating sets, and state whether limits apply
per note or per dataset. The fixed contract accepts at most 512 windows and
4,096 total reference facts per note; applications sum verified per-note counts.
Completeness remains a caller annotation claim, not a proof of clinical truth.
