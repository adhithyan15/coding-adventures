## Evidence harnesses leave retrying to their generator

### Fixed

- The evidence prelude passes `max_retries: 0`. Its generator already redraws 100 times before
  reporting exhaustion, so once `check_property` honoured the option an exhausted case cost
  101 * 100 draws and `discarded` read 10100 instead of 100 (`d202a_fuzz_negctl`). Every
  generated evidence harness is regenerated; no other line changes.
