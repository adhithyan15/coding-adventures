---
category: Compiler / VM / language pipeline
---

# Stored training cursors require schema validation before equality

A public training-state dataclass can be constructed or replaced without the
validated factory. Python equality does not enforce its annotated schema:
`False == 0`, `True == 1`, and integral floats compare equal to matching
integers. Validating only the caller cursor after matching it to stored state
therefore admitted four malformed stored cursors and reached VM writes.

Validate the stored sequence ID and cursor independently with the same strict
schema used for caller metadata, before comparing them or executing VM
instructions. Require exact integer cursor types, excluding booleans, and
check the supported range and sequence-string bounds. A factory-created state
is not evidence that a later public state object still satisfies those rules.

The retained regression pairs each malformed stored value with a valid caller
integer and observes interpreter writes through a delegating hook. Rejection
must occur with zero writes and unchanged input state. Include valid first-step,
snapshot continuation and penultimate-to-terminal controls so rejecting every
call cannot satisfy the test. These are bounded Python ingress checks, not a
proof of arbitrary object confinement or complete CWE absence.
