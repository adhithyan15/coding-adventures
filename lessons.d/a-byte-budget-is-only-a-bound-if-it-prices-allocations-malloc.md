---
category: Cryptography & security review
---

# A byte budget is only a bound if it prices allocations (malloc floor, hash-table minimum) and the combined worst case is measured

**What went wrong** (`hnl-builder`, third security review, CWE-400).  The
builder refuses work against two byte ledgers: what it stores, and what
`flatten()` would produce.  Both were calibrated on realistic designs
(chains of gates, a register file) and both under-counted on adversarial
ones:

- The storage prices were *payload* sizes: a one-byte name was charged
  `round16(len)` = 16 bytes and a map entry an average slot.  The allocator
  hands out no block under 32 bytes, and a `HashMap` with one entry is a
  four-bucket table (320 bytes for a 72-byte slot).  A netlist of one-port
  instances used 1.12 times its charge; one-pin cells 1.16 times.
- The flat ledger mirrored the format's accounting but skipped the one
  data-dependent part (colliding flattened names) and relied on "28 MiB of
  slack".  A design built to collide used the slack: 21% under.
- Each ledger had been measured at its own limit, never both at once.  One
  process can fill both with unrelated parts (stored-but-unused modules
  plus a small top that flattens to a lot): 259 MiB at the defaults against
  a 256 MiB envelope, 318 MiB with the limits raised to their ceilings.

**The fix.**  Price allocations: `chunk(payload) = max(32, round16(payload
+ 8))` per separate heap block, hash tables at their real bucket count,
growing containers at their worst moment, record sizes from `size_of`.
Charge the data-dependent case as if it always happens (every prefixed
name collides).  Lower the ceilings until the *combined* worst case fits.

**What to do differently.**

1. A cost model must be validated by measuring `real / charged` on the
   shapes with the most overhead per charged byte (the smallest possible
   thing, repeated; the thing with the most separate allocations), with a
   counting allocator and with the process high-water mark.  A ratio above
   1.0 anywhere means the model is not a bound.
2. "Slack absorbs it" is not a bound.  If a term depends on data the model
   cannot see, charge its worst case for everything.
3. When several budgets guard one process, test the design that sits on
   the accept boundary of **all of them at once**, and make the test
   assert both that it is accepted inside the envelope and that one step
   more on either axis is refused.  A threshold that no accepted shape
   comes near does not bind.
4. Sweep a limit one byte at a time across a small design: that reaches
   the refusal arm of every charge site, which targeted tests miss.
