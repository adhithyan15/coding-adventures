## Unreleased — the instruction budget is checked only where a program can go backwards

- **Behaviour change.** The budget used to be compared before every
  instruction. It is now checked at check points: at slice entry, and
  immediately after every taken jump with a negative offset (the only way
  BVM02 code can move to a lower offset). Every instruction is still counted.
  - Bound: with `L` the code length in bytes, a slice with budget `b >= 1`
    executes at most `b - 1 + L` instructions; a slice with budget 0 executes
    none. BVM03, "Instruction Budget", has the proof.
  - A program that loops for ever always ends in `BudgetExceeded`, having
    executed at least its budget. `BudgetExceeded` is never reported below
    the budget.
  - Straight-line code is no longer interrupted: it runs to its end and
    reports `Halted`, possibly with more instructions than its budget. Before,
    it was stopped at exactly the budget.
  - A slice stopped by its budget leaves the cursor at the target of the jump
    it just took, with the jump counted.
  - `instructions_executed` is still the exact count.
- Why: the per-instruction check cost about 46 of 1,380 CPU cycles per lap of
  a pin-toggling loop on the ESP32 (measured with an unshipped variant).
- New cargo feature `meter-in-memory`, off by default. It compiles the meter
  a second way (count before decoding, end-of-slice accounting out of line)
  with identical behaviour. The same source measured in opposite directions
  on two CPUs, so a board crate chooses. Exploratory medians, CPU cycles per
  gap, `toggle` / `mix`:

  | | ESP32 | Pico | Uno R4 WiFi |
  | --- | --- | --- | --- |
  | before | 1,380 / 1,471 | 1,349 / 1,415 | 1,318 / 1,426 |
  | default | 1,414 / 1,494 | 1,346 / 1,406 | 1,282 / 1,368 |
  | `meter-in-memory` | 1,319 / 1,372 | 1,429 / 1,485 | 1,302 / 1,380 |

  Measured afterwards from clean checkouts, before and after in one session
  (five trials per cell, all matching the oracle), with the ESP32 on
  `meter-in-memory` and the Arm boards on the default: ESP32 1,380 / 1,471
  to 1,319 / 1,372, Pico 1,349 / 1,415 to 1,344 / 1,405, Uno R4 WiFi
  1,318 / 1,426 to 1,282 / 1,368. The interpreter loop grows on the ESP32
  (3,724 to 4,134 bytes) and the Uno R4 (3,364 to 3,552) and shrinks on the
  Pico (3,796 to 3,644). MicroPython bytecode on the same ESP32 measures
  1,262 on `toggle`, so the interpreter is still 57 cycles behind there.

- New test `tests/budget_horizon.rs`: seeded random programs against a
  reference interpreter (status, exact count and cursor of every slice),
  counted and endless loops against arithmetic on their layout, random bytes
  against the bound, and the two worst cases that reach it. Negative control:
  with the backward-jump check removed, the counted-loop test fails on the
  bound and the endless-loop test fails on its board watchdog.
- `tests/cursor_exits.rs` pins the new stopping points; `tests/faulting_hal.rs`
  checks every budget of a looped blink and that a board fault inside a loop
  is the same fault however the run is sliced; `tests/slot_model.rs` scatters
  a no-effect backward jump through its programs so that sliced runs still
  pause.
- `BUILD` runs the tests under both compilations of the meter.
