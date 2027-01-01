## Unreleased — one typed signature table

- New module `signature` (BVM25 work item 2; BVM22 precondition 5): a row
  for each of the 33 instructions (`INSTRUCTIONS`, `instruction_signature`)
  and each of the 54 capabilities (`CALLS`, `call_signature`), with the
  accepted type sets of the operands in pop order, the result, the
  value-dependent faults in the order they are tested with the operands
  popped, the handle kind, whether the call closes its handle and whether it
  returns at once.
- `stack_effect`, which `validate` uses, now takes its numbers from that
  table instead of its own match. Every instruction and capability id gives
  the same `(pops, pushes)` as before.
- The Warrant evidence manifest is refreshed for the new source digest.
