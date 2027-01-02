# Brainfuck Interpreter Conformance Corpus (`brainfuck-interpreter-v1`)

Language-neutral conformance corpus for pure in-memory Brainfuck byte-tape
interpreters, aligned with `code/specs/BF08-brainfuck-observable-behaviour.md`.

This corpus covers the standalone `brainfuck` interpreter identity and is
distinct from Route-A compiler identities (`brainfuck-ir-compiler`,
`brainfuck-{wasm,jvm,clr}-compiler`).

## Frozen Semantics

1. **Tape & Cells**: 30,000 unsigned 8-bit wrapping cells (`0..29999`), all
   initialized to `0`, pointer starting at `0`. `+` and `-` wrap modulo 256.
2. **Off-Tape Pointer Movement**: `>` and `<` move `pointer` freely without
   trapping. Only cell touches (`+`, `-`, `.`, `,`, `[`, `]`) when
   `pointer < 0 || pointer >= 30000` trap with `Trap.Bounds`, preserving
   already-emitted `stdout` bytes.
3. **Raw Byte I/O**: `,` stores the next input byte (`0..255`) unchanged, or
   `0` at EOF (and keeps storing `0`). `.` appends the cell byte unchanged.
   No UTF-8 decoding or newline translation occurs.
4. **Comments & Prevalidation**: Characters outside `><+-.,[]` are ignored.
   1-based `(line, column)` tracking advances `line` on `\n` (LF). Stray `]`
   reports its own position; unclosed `[` reports EOF just after the last
   source rune. Loop nesting up to `83` is accepted; `>= 84` is refused with
   `nesting-limit`.
5. **Budgets**: Every executed instruction (`><+-.,[]`) counts as 1 step.
   Exceeding `max_steps` traps with `stepLimit` preserving partial `stdout`.
   Attempting to emit beyond `max_output_bytes` traps with `outputLimit`
   preserving the emitted prefix. `max_steps < 1` or `max_output_bytes < 0`
   is refused with `invalid-budget`.

## Files

- `schema.json` — JSON Schema for `cases.json`.
- `cases.json` — 56 literal conformance vectors (52 BF08 gold cases + 4 budget
  and ceiling cases).
- `CHANGELOG.d/` — Sharded CI-S20 changelog entries.
