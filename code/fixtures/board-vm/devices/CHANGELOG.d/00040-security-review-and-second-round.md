### Security

- After `internal` the contract has the library send one best-effort
  `RESET_VM` before it closes the handles, report the outcome in a new `reset`
  error field, and treat a failed reset as `board_unsafe` (`errors.after`).
  Before, a kept output could stay driven while the user saw `closed`.
- `check_api.py` refuses a number too large to hold (`1e999`) and nesting
  deep enough to exhaust the stack, instead of crashing or comparing with
  infinity.

### Changed

- `0x0101` as the answer to a run is `board_refused`; elsewhere it stays
  `busy`. A row for `upload` or `run` now overrides a code's `any` row.
- A BME280 step that does not fit its type during a read is
  `reading_out_of_range`; `calibration` comes only from the check `open`
  makes (register widths, a blank block, `dig_P1` of 0). `bme280` `read` no
  longer lists `calibration`. Eight vectors changed kind.
- A forever schedule that runs out of tick numbers raises the new kind
  `schedule_exhausted`, not `config`.
- Actuator state access: Lua raises when the LED is not open; AWK clears the
  value for `unknown` and `not_driven`; the session verb is `output_state`.
- The floor-division, on-duty and active-low texts are the spec's own.

### Added

- `errors.answers` (what `upload`, `run` and `any` cover), `errors.run_statuses`
  and `errors.raw_authority`, each compared with BVM26 and, for the first
  two, with BVM01's message-type and status tables.
- `system.retry.idempotent_declaration`: the property a user's driver sets to
  be retried, spelled per language.
- `actuator.latch_before_direction_covers`: `gpio.write`, `pwm.write` and
  code from `board-vm-eject`.
- Comparisons of the string-valued decisions with the spec's words, with
  controls that edit the spec as well as the fixture.
- BME280 vectors for an all-0xFF blank block and for the zero pressure
  divisor (27 vectors).

### Security (second round)

- The checker's prose lookups no longer fail open. Each sentence is searched
  for only in its owning section and must stand there exactly once; each list
  read from prose, the device-kind sentence and owner question 15 must match
  exactly once, so an earlier decoy cannot answer for a changed original.
- `not_kinds` on a device records what it must not be (`lsm6dsox` is not a
  `Thermometer`), so removing that sentence from the spec fails.
- Every backticked word of a PWM duty cell is compared, not only the first.
- The idempotence declaration is strict: only the boolean `true` declares
  it, any non-boolean value is `config`, it covers a re-run after a partial
  read, and a driver that overrides `read` does not inherit it. The contract
  lists what each language package must test (`"false"`, `0`, the subclass).
- Headings, tables and sentences inside a code fence (backticks or tildes)
  or an HTML comment are no longer read (`visible()`), so a hidden copy of a
  renamed section cannot pass for it.
- An absent `idempotent` is undeclared, and in Lua a field set to `nil` is
  absent (`absent_means`, `lua_nil_is`).
- The checker refuses, line by line, what it cannot read with confidence in
  BVM26, BVM04h and BVM01, and does not compare a refused spec: HTML
  comments, link-reference comments, malformed or unclosed fence lines, and
  indented code blocks (`unreadable()`). Fence openers are strict, so a code
  span at the start of a line is no longer taken for one.
- `tick_keys()` reads the tick sketch only when the spec has exactly one, in
  one fence, under the composition heading.
- Further refusals in the three checked specs: lines of HTML, a fence opener
  after a list or quote marker, odd line-break characters, setext, indented
  and tab-marked headings, and every link-reference definition. An indented
  line after a heading or a closed fence counts as an indented code block.
  Lines are split only at a line feed. The README's "Accepted limits" states
  where the line is drawn.

### Documentation

- The README says `bme280_reference.py` is a test oracle and never a shipped
  implementation, following the owner's decision (2026-12-28) that drivers
  are written once, in Rust.
