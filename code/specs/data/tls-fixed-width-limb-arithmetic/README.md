# TLS fixed-width limb arithmetic oracle validation

`cases.json` is the compact versioned fixture for the equations in
[`tls-fixed-width-limb-arithmetic.md`](../../tls-fixed-width-limb-arithmetic.md).
Its mathematical provenance is that contract's definitions; this is not an
RFC test vector set. Explicit small examples pin single-limb boundaries,
`D = -B`, and little-endian multi-limb carry, borrow, and ordering behavior.

`oracle.py` uses only the Python standard library. The integer oracle derives
`(result, carry_or_borrow)` from unbounded integer equations. A separate
bit-at-a-time checker independently recomputes every result, including every
small-width exhaustive case and deterministic 32/64-bit samples. Range checks,
per-limb reconstruction, full multi-limb reconstruction, pinned edge outputs,
and observed-output mutation controls are also checked. The compact receipts
pin a count and SHA-256 over canonical decimal input/output rows; the inputs are
generated deterministically, not stored as a large dump.

Run from the repository root with:

```bash
python3 code/specs/data/tls-fixed-width-limb-arithmetic/oracle.py --check
```

`--check` exhausts both operations over all `a`, `b`, and input-bit values at
4 and 8 bits (512 and 131,072 cases per operation, respectively). At 32 and 64
bits it checks 128 boundary-grid and 256 SplitMix64-seeded cases per operation.
The `--print-receipts` mode recomputes the receipt JSON for review; it does not
rewrite the pinned fixture.

This is **oracle validation only**. There is no candidate implementation in
this work item, so the receipt does not establish candidate conformance,
constant-time behavior, or a generated proof. Keep candidate replay, its
mutation controls, and timing assumptions for F03c. No narrow CI hook currently
runs this stand-alone spec-data oracle; CI integration should be staged with
F03c rather than broadening repository workflow here.
