---
category: Testing & coverage
---

# A reserved filename regression needs an ordinary-name positive case

The Nat CLI arity regression covered the reserved filename and its explicit
`./--nat` form, but the suite did not separately prove that a normal bare file
name still takes the legacy path. That left a broad one-file regression
undetected if a change rejected every single-argument invocation.

When testing a mode token that collides with a filename, keep three controls:
the bare reserved token must refuse, the explicit `./--mode` path must succeed,
and an ordinary bare filename must still succeed with the expected bytes. If
the current stage has not shipped a later mode, test its name as a legacy file
only when that stage-specific boundary matters.
