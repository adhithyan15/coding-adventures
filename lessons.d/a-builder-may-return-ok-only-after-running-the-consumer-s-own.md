---
category: Cryptography & security review
---

# A builder may return Ok only after running the consumer's own check, and its resource budget must be one counter shared by the whole artefact, never one per module

`hnl-builder` (Rust) failed its pre-push security review twice on the same
two mistakes.

1. **Budgets were per module.**  Cells, net bits and pins each had a limit,
   but a fresh counter started in every `define_module`, and pins were priced
   at a fraction of what they cost (output pins at nothing).  Twelve sibling
   modules, each just under the limit, took 966 MB; 4.9 million pins took
   2.5 GB and 20 s.  Every single limit held; the sum did not.
2. **`finish()` predicted the consumer instead of asking it.**  The builder
   re-implemented part of `gate-netlist-format`'s `flatten()` accounting
   (cells, bits) and returned `Ok` for designs that `flatten()` then refused
   for reasons it had not copied (hierarchy depth, name bytes).

**Do instead:**

- Put **one** ledger in the state every sub-builder shares, in a unit that
  tracks real cost (estimated bytes), and charge it before every allocation
  for everything stored: items, pins in both directions, name bytes.  Then
  measure the whole process (peak RSS and wall time, release build,
  including the final `finish()`), with shapes that spread the load over
  many modules, not just one big one.
- When `Ok` is meant to promise that a downstream check passes, **run that
  check** before returning `Ok`.  Keep the prediction too, but only as the
  cheap early refusal that bounds what the real check can cost; say in the
  docs which parts of it are exact and which are not, and add a randomized
  test asserting `finish().is_ok()` implies `consumer().is_ok()`.
