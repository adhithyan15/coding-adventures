## Unreleased — Unary operators in place, a one-check GPIO write, and the Pico loop in SRAM

CPU cycles per GPIO write, embedded module, five trials each:

| Build | ESP32 toggle | ESP32 mix | Pico toggle | Pico mix |
| --- | --- | --- | --- | --- |
| previous entry | 1,405 | 1,503 | — | — |
| this entry | 1,380 | 1,471 | 1,349 | 1,415 |

The Pico's previous full run (before both entries) measured 1,883 and 1,985.

- `NEZ_U32` and `BOOL_TO_U32` rewrite the top slot in place when it has the operand type. Otherwise they take the old pop-and-push path, so errors are unchanged.
- `GPIO_WRITE` takes a handle under a bool with one check. Any other operands are popped one at a time (level first, then handle), as before.
- `DROP` no longer builds a whole `Value` through `pop` only to discard it. A popped byte buffer is still wiped.
- Under `hot-path-in-ram`, the dispatch loop and `call` are `#[inline(never)]`. On the RP2040, link-time optimisation had inlined the loop into its caller in flash, so its `.data` section was ignored and only `call` ran from SRAM. The ESP32 image is unchanged by this.
- The Pico bench now enables `hot-path-in-ram`. The bench's Pico footprint is now computed from section addresses: once `.data` holds code, GNU `size -B` counts it as text and the RAM figure dropped it (6,088 bytes in the embedded `toggle` image).
- `tests/cursor_exits.rs` gains cases for:
  - the unary operators (results, a wrong operand, an empty stack);
  - `GPIO_WRITE` (the usual order, swapped operands, a missing or wrong handle);
  - `DROP` of a handle and a bool.

  They passed on the interpreter before this change. Negative controls: an inverted `NEZ`, a fast path that leaves the depth, and a fast path that also accepts swapped operands each fail it.
