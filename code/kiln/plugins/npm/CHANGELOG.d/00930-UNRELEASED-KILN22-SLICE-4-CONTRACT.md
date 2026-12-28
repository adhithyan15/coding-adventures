### [Unreleased] KILN22 slice 4: contract coverage for the pilot gate

- `Pack.CoversContract` says whether declared tests stand for every block of a
  Warrant contract, for the gate to ask of base's copy and of the head's.
- The `warrant-names` check accepts a test whose declared name is in
  `Action.RetiredTests`, so a block can be removed in one change and its test in
  the next. Every block of the contract still needs its test.
