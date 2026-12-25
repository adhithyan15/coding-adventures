## Unreleased - the engine runs only what was counted

### Security

- `runNetlistJson` gave the engine the user's text, which it reads differently:
  an `.end` inside `.control` or an unused `.subckt` let a large analysis run
  unbudgeted (CWE-436). The engine now gets a deck rebuilt from the parser's
  cards and `.control` write lines only.
- Result copies from `write`, `wrdata`, `.print`, `.four` and `.measure` are
  counted in the value budget (CWE-770).
- At most 100 analysis cards, 100 output cards with 1,000 probes, and 16 write
  lines naming 100 probes (CWE-407, CWE-770).
- Step runs are materialised one at a time.

### Changed

- Analysis and `.print`/`.save` lines inside `.control` blocks are ignored by
  `runNetlistJson`, as they already were by `runNetlist`; they used to fail the
  run or be read by the engine alone.
