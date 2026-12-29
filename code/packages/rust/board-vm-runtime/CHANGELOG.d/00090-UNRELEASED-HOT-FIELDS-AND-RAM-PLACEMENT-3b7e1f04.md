## Unreleased — Hot fields first, in-place arithmetic, and an optional RAM-resident loop

Measured on the ESP32 bench, size-optimised build, embedded module, five trials per row, every row with no cache set shared by three hot lines. The figures are CPU cycles per GPIO write, `toggle` / `mix`:

| Change, cumulative | toggle | mix | loop bytes |
| --- | --- | --- | --- |
| before | 1,638 | 1,782 | 5,208 |
| jump-target helpers always inlined | 1,535 | 1,686 | 5,304 |
| instruction offset and budget kept in locals | 1,531 | 1,704 | 5,013 |
| `U8`/`U16` slots hold a zero-extended `u32` | 1,531 | 1,693 | 4,680 |
| binary operators and comparisons work in place | 1,508 | 1,634 | 3,936 |
| `Runtime` fields ordered hot-first (`repr(C)`) | 1,405 | 1,503 | 3,578 |

- `Runtime` is `#[repr(C)]` with `stack_len`, the stack, the locals and the handles first and the 36-byte side-table entries last. Laid out by the compiler, `stack_len` sat 1,512 bytes into the struct, beyond an Xtensa load's 1,020-byte offset, so every push and pop built the address first.
- `ADD_U32` … `LT_U32` overwrite the lower operand and drop the top slot when both operands are integers. Every other case runs the old pop, pop, push sequence, so error kinds, offsets and the stack an error leaves are unchanged.
- `U8` and `U16` slots now carry their value zero-extended in a `u32`, so an integer slot reads as one load whatever its width.
- The dispatch loop keeps the instruction offset, the remaining budget and the return value in locals and writes them to the `RunCursor` once when the slice ends.
- New cargo feature `hot-path-in-ram`, off by default: places the dispatch loop and `call` in RAM on chips that run flash through a cache (`.iram1.*` on Xtensa, `.data.*` on Arm). The ESP32 bench turns it on. From cached flash the loop's speed depended on what else shared its cache sets: identical interpreter code measured 2,485 and 3,052 cycles per `toggle` write in two images. This corrects the previous entry, which rejected IRAM placement at 1,990 cycles; that comparison was confounded by cache-set conflicts in the flash build it was compared with.
- New `tests/cursor_exits.rs`: the cursor (`ip`, `instructions_executed`, `return_value`) and the stack depth after every way a slice ends (halt, return, end of code, budget, decode error, underflow, overflow, type mismatch on either operand, bad jump taken and not taken, HAL error), plus the in-place operators' results. Written against the interpreter before these changes and passing unchanged on both. Negative controls: an off-by-one executed count fails 13 cases; a decode error that advances `ip` fails one; an in-place operator that keeps both slots fails four unit tests.
