# Generate `replicate` and `to_bytes` (WX-D1, VER04k 2.2)

## Added

- The evidence generator translates `replicate(x, n)` and `to_bytes(xs)` in v1 bodies; both were
  W0701. A zero-argument model can now state a limit value such as
  `to_bytes(replicate(65u8, 16384))`.
- The gated prelude region `seqbuild` holds them. Each call checks the element cap (65,536) and
  the data budget (64 MiB) before allocating, under the cumulative meter of the next entry.
- A document that calls either form gets the composite prelude, which declares `V::List`.
  Harnesses of other documents are unchanged.
- Fixture `wxd_build` with its checked-in harness: suites, agreement with the ground evaluator,
  properties and refusals. The checked-in harness omits the process-global panic-hook line
  (CI-S16, #21974), and its drift check tolerates exactly that line, as `gen_evidence --check` does.

`range`, `to_list` and the five D2 names are still W0701.

`to_bytes` panics
on an out-of-range element rather than truncating it. Whether a harness needs the composite
prelude for these forms is read off the emitted code, so every expression site is covered.
