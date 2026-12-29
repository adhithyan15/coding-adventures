## Unreleased — The decoder is always inlined

- `decode_next` and its byte readers are `#[inline(always)]`. The interpreter decodes once per instruction and then matches on the `Op`; out of line that was two dispatches per instruction with an `Op` passed through memory between them, and inlined the compiler folds them into one jump on the opcode byte, as MicroPython's interpreter dispatches. On an ESP32 at 240 MHz (BVM21 profiling, 2026-12-28), in a speed-optimised runtime build with eight-byte values, it cut the bench's `toggle` loop from 2,429 to 1,709 CPU cycles per GPIO write.
- The decoder's code is unchanged, so every caller gets the same results and errors.
