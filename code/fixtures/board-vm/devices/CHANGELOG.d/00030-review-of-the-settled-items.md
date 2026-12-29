### Changed

- Board errors are mapped by a `board_codes` table (code and answer, with
  `board_fault` as the default) instead of two codes on two kinds; `board` is
  no longer a session kind of any error.
- Each operation lists its own error kinds and says whether it `exchanges`
  frames; the shared `exchange_raises` set is stated once. An actuator's
  `close` can fail; a sensor's sends nothing.
- `safe` records that `on` needs `load="indicator"`; `power` also needs a
  port that latches before direction.
- Refusals mirror the rows of BVM26 section 6 and may name several errors.
- The I2C bound is proposed as 30 ms per transfer; `backoff_ms` stops at
  9999; times are 0..2^53-1; a PWM duty of zero steps is refused.

### Added

- `bme280_reference.py`, `bme280_vectors.json` and their tests: exact
  arithmetic with a 32-bit width check after every step, including the
  unsigned steps of the 32-bit pressure form, and hostile-calibration vectors.
- `check_api.py` reads the session kinds from BVM04h and the error codes from
  BVM01, and fails when either gains one the contract does not map.
- Invariants `I21`-`I23`; comparisons with eleven more spec tables; `table()`
  refuses a header that appears twice.
- A mutation sweep over every integer, boolean and named error in `api.json`.
