## Unreleased — the first sensor drivers (BVM26 item D1)

- `BusTransaction` and `compile::module`: one I2C transaction becomes one BVM1
  module, checked against the upload cap before anything is sent.
- `ResourcePlan` (BVM18): sealed, single-claim grants from a board table the
  application supplies.
- Sans-I/O `Bme280` and `Lsm6dsox` drivers with exact integer arithmetic.
- `Session` and `Sensor`: the executor over an injected `BoardLink` and
  `Clock`, with BVM26's error kinds, board code table and follow-up resets.
- Conformance transcripts in
  `code/fixtures/board-vm/devices/d1_transcripts.json`.
