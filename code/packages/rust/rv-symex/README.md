# rv-symex

Concrete-PC path enumeration for RV32I ([VOS-029a](https://github.com/adhithyan15/coding-adventures/issues/23467),
VOS30 section 10 item 1): every structural path through a byte image,
decoded with `riscv-simulator::decode`, with a fork budget that fails
closed.

## Class

**C** (contract component): SH2-SH11, SH13-SH15. State is fixed capacity
(`MAX_PATHS`, `MAX_STEPS`); every operation is total (ends and
truncations are values); enumeration moves state by value.

## What PR#1 holds

- `ForkLimit`: validated fork budget (`1..=MAX_PATHS`).
- `enumerate`: depth-first structural enumeration — both sides of every
  conditional branch, `jal` by immediate, `jalr`/system/unknown as named
  path ends, checked PC arithmetic throughout.
- `EnumerateOutcome`: `Covered` exactly when nothing was left
  unexplored; `Truncated` carries the covered prefix and the reason
  (`TooManyForks`, `PathTooLong`). No silent partial result.

## Follow-ups (same issue)

- Symbolic values and the differential against the concrete simulator.
- Per-path obligations, SAT replay, and the `fp-bitmap` X3.
