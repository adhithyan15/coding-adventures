### [Unreleased] KILN22 slice 4: contract coverage for the pilot gate

- `Pack.CoversContract` says whether declared tests stand for every block of a
  Warrant contract, for the gate to ask of base's copy and of the head's.
- The `warrant-names` check also accepts a test that base's copy of the
  contract names (`Action.PriorContracts`), so a block can be removed in one
  change and its test in the next. Every block of the head's copy still needs
  its test.
