### Fixes from the eighth security review

- Tests pin the price of the stops of `text up to` against
  `max_compile_steps` on both sides of its edge, for one set of stops and for
  the sum of two. A one-off error there changed which refusal came back.
- The documented compile memory of 750 to 1000 bytes per instruction is for
  lowering, on the patterns measured. The ambiguity check can use far more
  (about 1.18 GiB of heap, about 300 KB per instruction, on one pattern),
  bounded only by `max_ambiguity_check_bytes`.
- The `compare` state byte budget test also writes out the expected bytes.
