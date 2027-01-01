# BVM25 — A fast form for the live interpreter

**Status:** draft design with measurements, 2026-12-28, revised the same day
after an adversarial review (see "Review record"). Nothing in this document
is implemented in the runtime, and the review's verdict stands: the type pass
and the on-board loop are not started before the steps ahead of them in
"Work breakdown". The measurements are of the runtime at
commit `e4e3012717` and of a hand-translated prototype of the proposed loop
that lives only on the bench branch `claude/board-vm-fast-proto`.

Related: [BVM02](BVM02-board-vm-bytecode-ir.md) (the bytecode, which this
document does not change), [BVM03](BVM03-board-vm-rust-runtime.md) (the
runtime and its instruction budget), [BVM20](BVM20-interactive-to-native-benchmark.md)
and [BVM21](BVM21-board-vm-against-on-board-interpreters.md) (the bench and
the other interpreters measured with it), BVM22 (static capability tables),
whose "Run entry state" section lists what must hold before a run-time stack
check may be removed, and BVM27 (live control), whose run engine, slices and
program arena this design fits into.

## The question

On the bench's GPIO workloads the live interpreter spends about 1,400 CPU
cycles between two pin writes. wasm3 v0.9.0, an interpreter for WebAssembly
built for the same boards and measured through the same pin hooks, spends 380
to 590. Both run a loop that does a little arithmetic and writes a pin. This
document answers two questions:

1. Instruction by instruction, where does each interpreter spend the cycles
   of one lap?
2. What does Board VM change to close the gap, without changing the bytecode
   a host sends, without giving up any check a program can observe, and
   without `unsafe`?

The short answer to the first: no single part is slow. Board VM executes
about 1.4 to 1.8 times as many dispatches per lap as wasm3 (14 against 8 to 10 on `toggle`)
and each costs two to four times as many machine instructions, because every
instruction decodes its operands from bytes, moves tagged 8-byte slots
through a bounds-checked stack, tests the tags, and returns a `Result` that
the loop tests again. The capability call and the pin write are not the
difference.

The short answer to the second: translate the validated program, on the
board, at upload, into fixed-width operations over a frame of untagged slots,
and prove at the same moment what the interpreter checks today on every
instruction. A program the proof does not cover runs as it does today. A prototype of that loop, written in safe Rust and measured on
the same three boards, runs `toggle` in 330 cycles per
write on the ESP32 (today 1,376; wasm3 584), 471 on the
Pico (1,365; 587) and 292 on the Uno R4
(1,276; 392).

## The baseline, re-measured

The bench of BVM20, unchanged, at `e4e3012717` (the head with the
check-point budget of BVM03), clean tree, 30 trials per cell, every trial
matching the oracle, no retries. The figure is the median number of CPU
cycles between the end of one pin effect and the start of the next, as the
board's own cycle counter records it inside the pin hooks.

| Board | Workload | live | embedded | ejected C | wasm3 v0.9.0 |
| --- | --- | ---: | ---: | ---: | ---: |
| ESP32 DevKit V1 (Xtensa LX6, 240 MHz) | toggle | 1,376 | 1,376 | 61 | 584 |
| | mix | 1,443 | 1,443 | 62 | 454.5 |
| Raspberry Pi Pico (Cortex-M0+, 125 MHz) | toggle | 1,336 | 1,365 | 106 | 587 |
| | mix | 1,416 | 1,429 | 101 | 468 |
| Arduino Uno R4 WiFi (Cortex-M4, 48 MHz) | toggle | 1,232 | 1,276 | 76 | 392 |
| | mix | 1,308 | 1,362 | 78 | 382 |

The wasm3 column is from the BVM21 runs (`esp32-wasm3-b`, `pico-wasm3-b`,
`uno_r4-wasm3-c`), not re-measured here. `mix` makes two pin calls per lap (a
read and a write), so its lap is two gaps.

BVM03's budget section quotes 1,319 / 1,372 (ESP32), 1,344 / 1,405 (Pico) and
1,282 / 1,368 (Uno R4) for the embedded build at commit `374cc358ce`, and
says those must be measured again for a later runtime. This is that
measurement: at `e4e3012717`, which adds the check after a waiting call, the
ESP32 is 57 and 71 cycles slower than that table and the Pico 21 and 24.

Evidence: `board-vm-bench-runs/fast-interp-baseline-e4e3012/{esp32,pico,uno_r4}`,
each with `summary.md`, `environment.txt`, `meta.json`, the raw traces and
the images. One caveat is recorded there: other builds were running on the
host during this run, so its *iteration latency* rows (seconds to build and
flash) are not comparable with earlier runs. The cycle figures are taken on
the board and are not affected.

## How the breakdown was made

Without hardware. For each board, the bench's own embedded image for `toggle`
and for `mix` was built exactly as `build.sh` builds it, with debug
information added (the ESP32 image was checked to be instruction-for-
instruction identical to the one the baseline run flashed). The image's
workload function was then executed in a small instruction-level emulator
written for this purpose (Xtensa LX6 including the register-window overflow
and underflow exceptions; Thumb for v6-M and v7-M), with the pin and clock
ports stubbed, and every executed instruction recorded. A steady-state lap in
the middle of the run was cut at the same two points the bench cuts it: the
cycle-counter read that ends one hook and the read that starts the next.

Each executed instruction was attributed to a source line through the DWARF
line table (following inlining), and each source line to one of the
categories below. For wasm3, the threaded code wasm3 compiles for the same
workload was dumped on the host and laid out in the emulator's memory at the
addresses of the device image's operation functions, so the device's own
machine code for each operation ran.

The unit is **executed machine instructions**, not cycles. Cycles per
instruction come from dividing the hardware figure by the count: about 1.8 on
the ESP32, 1.5 on the Pico and 2.0 on the Uno R4 for Board VM.

The categories:

| Category | What is counted |
| --- | --- |
| fetch+decode | Reading the opcode and operand bytes, bounds-checking the read, building the decoded `Op` |
| dispatch | The jump table, and the jumps to and from an arm |
| budget | The instruction counter and the check-point test |
| bounds checks | Stack depth and local index tests, and the tests on slice accesses |
| type checks | Tests of a slot's tag |
| value traffic+op | Loading and storing slots (tag and payload), the stack length, and the operation itself |
| loop plumbing | Testing each arm's `Result`, the `while` condition, register saves and moves the compiler adds around the loop |
| cap: dispatcher | From `CALL` to the capability's own code: the id match |
| cap: operand pop+checks | Popping the call's arguments and checking their types |
| cap: handle check | Looking the handle up and checking it is open and current |
| cap: HAL call | Calling the board's pin function |
| bench hook (in gap) | The part of the bench's own hook that lies inside the measured gap; identical in kind for every contender |

## Where Board VM's instructions go

`toggle`'s loop is 14 bytecode instructions:

```text
top:  LOCAL_GET 0        handle
      LOCAL_GET 1        counter
      PUSH_U8 1
      AND
      PUSH_U8 0
      EQ                 level = (counter & 1) == 0
      CALL gpio.write
      LOCAL_GET 1
      PUSH_U8 1
      SUB
      LOCAL_SET 1        counter -= 1
      LOCAL_GET 1
      NEZ
      JUMP_IF_TRUE top
```

### toggle, one lap, by category

| Where the instructions go | ESP32 | Pico | Uno R4 |
| --- | ---: | ---: | ---: |
| fetch+decode | 100 | 119 | 106 |
| dispatch | 106 | 160 | 85 |
| budget | 38 | 26 | 20 |
| bounds checks | 84 | 97 | 86 |
| type checks | 47 | 54 | 37 |
| value traffic+op | 140 | 164 | 140 |
| loop plumbing | 152 | 169 | 88 |
| cap: dispatcher | 23 | 28 | 23 |
| cap: operand pop+checks | 23 | 29 | 25 |
| cap: handle check | 13 | 17 | 13 |
| cap: HAL call | 5 | 6 | 3 |
| bench hook (in gap) | 24 | 42 | 25 |
| **total** | **755** | **911** | **651** |
| measured cycles (embedded) | 1,376 | 1,365 | 1,276 |

### toggle, one lap, by bytecode instruction

The lap is cut inside the pin hook, so `CALL` appears as its two halves.

| # | Instruction | ESP32 | Pico | Uno R4 |
| ---: | --- | ---: | ---: | ---: |
| 1 | CALL gpio.write (return half) | 40 | 51 | 40 |
| 2 | LOCAL_GET | 52 | 59 | 44 |
| 3 | PUSH_U8 | 36 | 40 | 30 |
| 4 | SUB | 47 | 60 | 39 |
| 5 | LOCAL_SET | 53 | 69 | 45 |
| 6 | LOCAL_GET | 52 | 59 | 44 |
| 7 | NEZ | 40 | 47 | 34 |
| 8 | JUMP_IF_TRUE (taken, backward) | 78 | 95 | 64 |
| 9 | LOCAL_GET | 52 | 59 | 44 |
| 10 | LOCAL_GET | 52 | 59 | 44 |
| 11 | PUSH_U8 | 36 | 40 | 30 |
| 12 | AND | 48 | 61 | 40 |
| 13 | PUSH_U8 | 36 | 40 | 30 |
| 14 | EQ | 49 | 61 | 43 |
| 15 | CALL gpio.write (entry half) | 84 | 111 | 80 |

### mix, one lap (29 bytecode instructions, two pin calls), by category

| Where the instructions go | ESP32 | Pico | Uno R4 |
| --- | ---: | ---: | ---: |
| fetch+decode | 221 | 265 | 240 |
| dispatch | 218 | 335 | 176 |
| budget | 71 | 49 | 35 |
| bounds checks | 168 | 191 | 166 |
| type checks | 105 | 128 | 83 |
| value traffic+op | 313 | 332 | 289 |
| loop plumbing | 306 | 374 | 192 |
| cap: dispatcher | 36 | 50 | 41 |
| cap: operand pop+checks | 56 | 64 | 60 |
| cap: handle check | 29 | 38 | 28 |
| cap: HAL call | 8 | 9 | 6 |
| bench hook (in gap) | 47 | 83 | 49 |
| **total** | **1,578** | **1,918** | **1,365** |
| measured cycles (embedded, two gaps) | 2,886 | 2,858 | 2,664 |

Per instruction, `mix` costs what `toggle` costs: `MUL`, `ADD`, `XOR` 48 / 61
/ 40, `SHR` 51 / 63 / 42, `PUSH_U32` 56 / 67 / 49, `BOOL_TO_U32` 36 / 42 / 29,
`CALL gpio.read` 124 / 162 / 126 in total.

### Sizes

Read from the debug information of each image; the same on all three targets.

| Type | Bytes | Role |
| --- | ---: | --- |
| `Slot` | 8 | one operand-stack or local slot: a tag and a 32-bit payload |
| `Value` | 36 | the public value type; holds a byte buffer inline |
| `ByteBuffer` | 33 | a slot's bytes, kept in a side table beside the stack |
| `Op` | 8 | one decoded instruction |
| `RunCursor` | 44 | where a paused run resumes |
| `BudgetMeter` | 12 | |
| `HandleSlot` | 8 | |

So the stack no longer moves 36-byte values: a slot is 8 bytes and byte
buffers are in a side table. What is left of "value size" is the tag: each
slot is written as two words and read as two.

## The same lap in wasm3

wasm3 compiles the WebAssembly module, on the board, into threaded code: a
sequence of machine words, each the address of an operation function followed
by that operation's operands (slot offsets and constants). The module here
comes out of `clang -O2`, so the arithmetic is already folded. `toggle`'s
loop body is 8 operations against Board VM's 14 instructions, and `mix`'s is
16 against 29. Counting every operation function entered in a lap, which
adds the raw-call trampoline behind each call and the loop operation that is
re-entered when the loop continues, `toggle` enters 10.

### toggle, one lap, by wasm3 operation

| Operation | ESP32 | Pico | Uno R4 |
| --- | ---: | ---: | ---: |
| `op_u32_Xor_ss` | 21 | 23 | 13 |
| `op_u32_And_rs` | 18 | 21 | 12 |
| `op_SetSlot_i32` (twice) | 38 | 40 | 20 |
| `op_CopySlot_32` | 22 | 23 | 11 |
| `op_Call` | 41 | 49 | 35 |
| `op_CallRawFunction` | 18 | 23 | 19 |
| the host function (`gpio_write`) | 15 | 17 | 16 |
| `m3_Yield` | 3 | 2 | 2 |
| `op_i32_Add_ss` | 21 | 23 | 11 |
| `op_ContinueLoopIf` | 8 | 11 | 4 |
| `op_Loop` | 11 | 17 | 10 |
| bench hook (in gap) | 24 | 38 | 25 |
| **total** | **240** | **287** | **178** |
| window exceptions per lap | 5 | none | none |
| measured cycles | 584 | 587 | 392 |

`mix`'s lap is 478 / 571 / 357 instructions, with 18 window exceptions per
lap on the ESP32.

Three things in this table matter for the design.

1. **wasm3's operations are small because they are specialised.** An
   operation such as `op_u32_Xor_ss` is "load two slots at offsets read from
   the code stream, xor, keep the result in a register": 11 to 13 instructions
   on the Uno R4. There is no tag, no depth test and no `Result`, because the
   WebAssembly validator proved types and depths when the module was loaded.

2. **It only gets its intended dispatch on one of the three boards.** wasm3
   is written so that each operation ends by calling the next, and relies on
   the C compiler turning that call into a jump. On the Uno R4 it does (`bx
   r3`). On the Pico the operations are real nested calls (`blx`, then `pop
   {pc}`), and on the ESP32 they are windowed calls: `entry`, `callx8`,
   `retw` on every operation, and each time the nesting passes the eight-
   register window the CPU takes an overflow or underflow exception to spill
   or reload registers. The same `op_SetSlot_i32` is 10 instructions on the
   Uno R4 and 19 to 20 on the other two, and on the ESP32 about a quarter of
   wasm3's 584 cycles are window exceptions.

3. **Its call path is no shorter than Board VM's.** `op_Call`,
   `op_CallRawFunction` and the host function are 70 to 89 instructions;
   Board VM's dispatcher, operand checks, handle check and HAL call are 64 to
   80, and Board VM's includes a check wasm3 does not make (wasm3 passes a pin
   number; Board VM passes a handle and checks it is open and current).

## What the breakdown says

* The gap is the product of two factors: 14 dispatches against 8 to 10, and
  36 to 78 instructions per dispatch against 4 to 22.
* Of Board VM's 755 ESP32 instructions per lap, 131 are checks a validator
  could discharge once (bounds and types), 152 are the cost of every arm
  being fallible, 100 are decoding bytes that were already decoded once by
  the validator, and about half of the 140 in value traffic is the tag.
* Removing the checks from the present loop is not enough. An earlier
  experiment that removed the per-instruction stack and budget checks from the
  stack interpreter moved the ESP32 from 1,380 to 1,241 cycles, and the
  whole budget category above is 20 to 38 instructions of 651 to 911. The
  instruction count per lap has to fall, not only the cost of each.
* The call path is not where the difference is, on any board.
* A loop that makes no call per operation avoids what costs wasm3 most on two
  of the three boards.

## The design

### Outline

```text
  host                       board, inside PROGRAM_END                    board, at run
  ----                       -------------------------                    -------------
  BVM1 bytecode --frames-->  CRC, validate (as today)  ---- commit --->   stack interpreter
  (unchanged)                     |                                       (always possible)
                                  v
                             type pass --> translate --> image check
                                  |             |             |
                                  +--- any "no" + ------------+--> no image (a legal state)
                                                              |
                                                              v
                                                      image in the cache --->  fast loop
```

The bytecode format, the validator's verdicts and every result a host can
read from a run are unchanged. The fast form is private to the board: it is
never sent, stored in a module slot, or read back. Ejection reads the
bytecode and is not affected. The stack interpreter stays in the runtime; it
runs whenever there is no image, and it is the reference the fast loop is
tested against.

"No image" is never an error. A module that validates always commits and
always runs; the only thing translation decides is which loop runs it.

### One signature table, built first

Everything below depends on a table that does not exist yet as data: today
each instruction's and each capability's operand types are written out in
the interpreter's arms (`pop_u16`, `pop_gpio_mode`, ...). The first
implementation step, before any translator, is to make that table one
generated artefact that three consumers read: the stack interpreter's arms,
the type pass, and the translator. It extends the shared stack-effect table
BVM22 already requires.

Per instruction and per capability call, the table gives:

| Column | Example: `gpio.open` | Example: `gpio.close` |
| --- | --- | --- |
| operands, in pop order, each with its accepted type set | mode: `{u8}`; pin: `{u8, u16}` | handle: `{handle}` |
| result type | `handle` (kind GPIO) | none |
| value-dependent faults, in the order they are tested, with how many operands are popped when each is raised | mode not in 0..=3: `TypeMismatch`, 1 popped; no free handle slot, a GPIO handle already open on the pin, or a pin another owner holds: `ResourceBusy`, 2 popped; HAL error, 2 popped, no handle allocated | closed, stale or wrong-kind handle: `HandleNotFound`, 1 popped; HAL error, 1 popped, **handle stays open** |
| handle kind required | none | GPIO |
| closes its handle operand | no | yes |
| returns at once (not a check point) | yes | yes |

The accepted sets of the 33 instructions, as the interpreter has them at
`e4e3012717`:

| Instructions | Operands | Result |
| --- | --- | --- |
| `ADD SUB MUL AND OR XOR SHL SHR` | two of `{u8, u16, u32}` | `u32` |
| `EQ LT` | two of `{u8, u16, u32}` | `bool` |
| `NEZ` | `{u8, u16, u32}` | `bool` |
| `BOOL_TO_U32` | `{bool}` | `u32` |
| `JUMP_IF_FALSE JUMP_IF_TRUE` | `{bool}` | |
| `PUSH_FALSE PUSH_TRUE`, `PUSH_U8`, `PUSH_U16`, `PUSH_U32`, `PUSH_I16` | | `bool`, `u8`, `u16`, `u32`, `i16` |
| `DUP OVER SWAP DROP LOCAL_GET LOCAL_SET RETURN_TOP` | any | the operand's own |
| `PUSH_BYTES` | | `bytes` |
| `HALT NOP JUMP` | none | none |
| `CALL_U8 CALL_U16` | the called capability's row | the called capability's row |

A type set in the table has eight members: the seven a fast-form slot can
hold (see "Types: what the type pass proves") and `bytes`. `bytes` is never
held in a fast-form slot; a program that would need one has no image
(`UsesByteValues`, "Byte buffers").

One invariant of the table is itself tested: **an arm does not look at the
tag of an operand beyond testing that it is in the accepted set.** `SUB`
must compute the same for a `u8` 5 and a `u32` 5. The fast form depends on
it twice: an untagged slot whose set has several members has forgotten
which one it holds, and the bridge call below must write some tag when it
hands such a slot to an existing arm. The test runs every arm with every
member of each accepted set for the same value and requires the same
result, effects and faults.

A second tested invariant covers every call marked "closes its handle
operand": **if the arm returns an error, the handle table entry is still
open and nothing was rewritten; if it succeeds, exactly the operand's entry
is closed and no other.** The close masks rely on both halves.

`gpio.open`'s mode is the case that shows why value-dependent faults belong
in the table: mode 4 is a `u8`, passes any type rule, and is a `TypeMismatch`
at run time with the mode popped and the pin still on the stack. In the
table such a range is data: the fault names its operand, and its test is a
`const fn` predicate that the interpreter calls too, so the type pass and
translator do not write the rule again.

Three places where the code is more particular than "the table's order"
suggests:

* `network.udp.read_bytes` refuses a length above 32 (`ByteBufferTooLarge`,
  1 popped, the HAL not asked) like the other bounded reads. It did not
  until this table listed what each call checks.
* A DNS exchange tests its response length (0 or above 32) only after every
  operand is popped, and retry and fallback test the wait bound before it.
* A DNS row lists a malformed hostname before a too-long query, but the
  encoder reports whichever it meets first as it walks the hostname.

### The frame

One array of untagged 32-bit slots holds everything a fast run computes with:

```text
  slot  0 .. 7                  the eight locals
  slot  8 .. 8 + max_stack-1    operand stack position 0, 1, 2, ...
  then K constant slots         written only by the image's prologue
  then 1 temporary              used only inside a swap
  the rest, to a power of two   never named by a checked image
```

`K` is 8 on the ESP32 and Pico and 6 on the Uno R4. (The Uno R4's 32-slot
frame would leave room for 7; 6 is a choice that keeps one slot spare, not
what the frame forces.) "Slot limit" below means `8 + max_stack + K + 1`.

`max_stack` is 32 on the ESP32 and Pico and 16 on the Uno R4, so the frame is
64 or 32 slots: 256 or 128 bytes. It is **added** to the runtime: the tagged
stack and locals (320 and 192 bytes) stay, because the stack interpreter
stays and because a kept stack is tagged.

A stack position is a fixed slot. There is no stack pointer at run time: the
translator recomputes the depth before every instruction with the same
function `validate` uses, and writes each operand's slot number into the
operation. (`validate` itself keeps no per-instruction result. It proves in
one pass, over a 256-position window, that every path reaches each
instruction with one depth.)

A slot has no tag because the type pass has proved what its type can be at
every use. A `bool` is 0 or 1; a `u8` or `u16` is zero-extended, as in
today's slots; an `i16` is sign-extended; a handle is `index | generation <<
8`, with generation 0 meaning "closed copy" (see "Handles").

The whole frame is zeroed at the start of every fresh run. A fresh run
clears the locals today; zeroing the stack positions as well means no value
of an earlier run, and no handle copy of an earlier run, is ever in a slot.

### The operation word

Every operation is one 32-bit word, optionally followed by literal words:

```text
   31      24 23      16 15       8 7        0
  +----------+----------+----------+----------+
  |    c     |    b     |    a     |    op    |
  +----------+----------+----------+----------+
  a, b, c: slot numbers, or a small constant, or a count, by operation
```

Examples from the prototype:

| Operation | Meaning |
| --- | --- |
| `TRAP` (operation 0) | end the run with `BoardFault`; never emitted except as fill |
| `ADD a b c` | `slot[a] = slot[b] + slot[c]` (wrapping, as today) |
| `ANDI a b c` | `slot[a] = slot[b] & c` |
| `LOADK a imm16` | `slot[a] = imm16` |
| `MULK a b` + literal | `slot[a] = slot[b] * literal` |
| `COUNT n` | count `n` instructions |
| `JNZ a n off` | count `n` instructions; if `slot[a] != 0`, jump `off` words, and if `off` is negative this is a budget check point, at depth `a - 8` |
| `JMP d n off` | count `n`; jump `off` words; a check point if `off` is negative, at depth `d` |
| `GPIO_WRITE a b n` | count `n`; check handle `slot[a]`; write level `slot[b]` |
| `HALT n d` | count `n`; the run halts with stack depth `d` |

The loop reads a word and matches on its low bits:

```text
  loop {
      let word = code[pc & (CODE_WORDS - 1)];
      pc += 1;
      match word & OP_MASK {
          TRAP => break BoardFault,
          ADD  => s[a] = s[b].wrapping_add(s[c]),
          ...
      }
  }
```

Every slot number is masked to the frame's size and the program counter to
the code array's size, both powers of two. In safe Rust that removes the
bounds check without `unsafe`: the compiler can see the index is in range.
`OP_MASK` covers a power of two and every value has an arm, so the dispatch
needs no range test. The program-counter mask is not free: it is one
instruction on every fetch (`extui`, `uxtb` or `ands`), and it is in every
prototype figure below. Removing it needs `unsafe` or a bounds check that
costs more.

**What a jump offset is relative to.** `off` is a signed count of words
added to the index of the word *after* the jump (the program counter has
already been advanced past the jump when the offset is added). So `off =
-1` is a jump to itself, and a jump's target is at or before its own word
exactly when `off` is negative. Every such jump, conditional or not, is a
check point when taken; there is no other way for the program counter to
decrease, and the image check enforces that no other operation carries an
offset.

**Arithmetic on values an image supplies is total.** The counter is
decreased with `wrapping_sub`; the index of a literal word is masked like
any fetch; a jump target is `pc.wrapping_add_signed(off)` and then masked;
the clock test is `now_ms.wrapping_sub(slice_start) >= wall_ms`. None of it
can panic, whatever the words are.

The masks are the last line of defence, not the argument for correctness.
The image check below establishes, without the masks, that every field is in
range.

### Types: what the type pass proves

A type is a **set**: seven bits, one for each of `unit`, `bool`, `u8`, `u16`,
`u32`, `i16`, `handle`. (Bytes are not in the set; see "Byte buffers".) Sets
join by union. The end of the code (offset `code.len()`, the implicit halt)
is a join like any jump target when something jumps to it. An instruction or call may consume an operand only if the
operand's set is a **subset** of the set the signature table accepts. So a
loop counter that is `u16` on the first lap and `u32` on every later one has
the set `{u16, u32}`, and `SUB`, `NEZ` and `AND` accept it, because they
accept every integer width and compute the same result for each: the value
is zero-extended in the slot whichever it is.

**Locals are typed flow-insensitively.** Each local has one set for the
whole program: the union of the types of everything any `LOCAL_SET` stores
in it. A `LOCAL_GET` pushes that set. Beside the sets, an 8-bit
**definite-assignment mask** is carried along every path and intersected at
joins; a `LOCAL_GET` of a local whose bit is clear adds `unit` to what it
pushes, because a fresh run leaves an unassigned local `unit`.

**Stack positions are typed flow-sensitively and must agree exactly at
joins.** At a jump target, every incoming path must give every live stack
position the same set. Compilers leave the stack empty at almost every join,
so this costs little.

**The pass repeats until nothing changes.** One pass walks the program once,
in offset order. It may enlarge a local's set (a `LOCAL_SET` stored a type
not yet in it) or the recorded state of a target first reached by a backward
jump (below). Whenever a pass changed anything, another pass runs with the
enlarged sets. A local's set can grow at most seven times, so the worst case
is bounded (57 passes for eight locals, before counting late targets); the
implementation stops after **four** passes and reports `TypePassLimit`. The
bench workloads need two. The corpus tool reports the distribution for real
SDK output before four is fixed.

**Code reached only by a later backward jump** (a bottom-tested loop: `JUMP
cond; body: ...; cond: ...; JUMP_IF_TRUE body`). When the pass arrives at
`body` nothing has reached it yet. `validate` handles this for depth by
keeping the previous depth as an assumption and checking the later jump
against it. The type pass keeps a small table of such **late targets**:
offset, depth, the sets of its live stack positions, and its assignment
mask, filled in when the backward jump is met and used by the next pass. In
the first pass the code is walked with empty sets and a full assignment mask
(nothing is proved from that pass; it only collects).

**The accepting pass** is one in which nothing changed, and in which:

1. every operand's set is a subset of what its consumer accepts;
2. at every jump, the stack sets and depth equal the target's;
3. at every **backward** jump, the jump's assignment mask is a superset of
   the mask recorded at its target (`TypeMismatchPossible` otherwise). A
   target first reached by falling through was walked with the fall-through
   path's mask, and a forward jump is intersected into its target before the
   target is walked; a backward jump arrives after the target's code has
   already been typed, so it may only bring at least what that code was
   typed with. A late target keeps its own record: its mask is the
   intersection over the edges that reach it, and the same test applies to
   each of them;
4. every position or local whose set contains `handle` has exactly the set
   `{handle}` (needed by "Handles" below);
5. every `RETURN_TOP` operand's set is a single type, because the returned
   value's tag is reported to the host;
6. every instruction and call is in the fast set, and no fixed-size record
   below overflowed.

Condition 3 is what refuses this program, which `validate` accepts: a
forward conditional jump over `PUSH_U8 1; LOCAL_SET 0` to a later `JUMP`
back to `h: LOCAL_GET 0; PUSH_U8 1; ADD`. On the path that skips the
assignment the stack interpreter faults with `TypeMismatch` at the `ADD`
(local 0 is `unit`). Typed with the fall-through mask alone, the fast form
would compute 0 + 1.

Otherwise there is no image, with the reason recorded. Whether the stack
left at each `HALT` and `RETURN_TOP` is all single types is recorded per
image as **keepable**: a run asked to keep its stack uses the fast form only
if the image is keepable (decided when the run starts).

The three bench workloads under this rule, checked by hand against their
bytecode:

| Workload | Local sets | Joins | Calls | Translates |
| --- | --- | --- | --- | --- |
| `toggle` | 0: `{handle}`; 1: `{u16, u32}` (`PUSH_U16 500`, then `SUB`) | loop head, stack empty, both locals assigned on both edges | `gpio.open` (constants 2 and 1, both `u8`, mode in range), `gpio.write` (`{handle}`, `bool` from `EQ`), `gpio.close` | yes, 2 passes |
| `mix` | 0, 1: `{handle}`; 2: `{u32}`; 3: `{u16, u32}` | loop head, stack empty | two `gpio.open`, `gpio.read` (result `bool`, then `BOOL_TO_U32`), `gpio.write` (`bool` from `NEZ`), two `gpio.close`; `RETURN_TOP` of local 2: `{u32}`, a single type | yes, 2 passes |
| `pulse` | 0: `{handle}`; 1: `{u8, u32}` (`PUSH_U8 5`, then `SUB`) | loop head, stack empty | `gpio.write` (`PUSH_TRUE` / `PUSH_FALSE`), `time.sleep_ms` (constants 100 and 200, `u16`, accepted `{u8, u16}`) | yes, 2 passes |

And two programs that correctly get no image. A loop that passes its `u32`
counter to `time.sleep_ms` (`{u16, u32}` is not a subset of `{u8, u16}`): the
stack interpreter runs it and faults on the second lap with `TypeMismatch`,
as it does today. A program that stores both a handle and an integer in one
local.

### Handles

A handle in a slot is `index | generation << 8`. The handle table entry
keeps what it keeps today: open, generation, kind, token. Every fast call
that takes a handle makes the stack interpreter's test, all three parts:
open, same generation, **same kind**. Allocation bumps the generation with
`wrapping_add(1).max(1)`, so an open handle never has generation 0.

**Closing rewrites the copies.** The generation is eight bits and wraps
after 255 reopens of one table entry. So the stack interpreter, when a
handle is closed, rewrites every equal handle on the stack and in the locals
to generation 0; otherwise a copy kept in a local would match the 256th
handle opened in that entry and reach a pin the program no longer owns. The
fast form must do the same, and cannot do it by scanning the frame for an
equal 32-bit value: an integer that happens to equal the encoding would be
corrupted.

So every close operation carries a **mask of the slots that hold handles at
that point**: the locals whose set is `{handle}` (8 bits, in the word) and
the live stack positions whose set is `{handle}` (one literal word, one bit
per position). The close compares only those slots with the closed handle
and rewrites the equal ones to `index` with generation 0. Condition 4 of the
accepting pass is what makes the mask exact: a slot either always holds a
handle or never does. Slots above the live depth are not in the mask and are
never read before they are written. Constant slots never hold a handle (a
handle is not a literal), and the temporary is dead outside a swap, so a
handle copy left in it is never read.

**Every closing call does this, not only `gpio.close`.** The signature
table marks each call that closes its handle operand. There are three:
`gpio.close`, `network.tcp.close` and `network.udp.close`. (The HAL's
`i2c_close`, `spi_close`, `uart_close` and `can_close` are release hooks the
runtime calls when it lets go of what a run holds; no capability calls them,
so no row closes a bus handle.) The two network closes, which go through the
bridge, carry the same two masks. Its existing arm rewrites the copies on the tagged stack, which
during a fast run holds only the call's own operands; the bridge then
rewrites the frame's copies through the masks, after the arm has returned
success. A close that faults rewrites nothing, as in the stack interpreter.

The prototype does not do this. Its `GPIO_CLOSE` only clears the table
entry, its handle test omits the kind, and its generation bump omits
`.max(1)`. None is on the measured lap except the kind test (one compare per
call); the figures below are of the prototype as it is.

### The translator

One forward pass over the bytecode, after the accepting type pass, keeping a
compile-time picture of the operand stack. The picture has one entry per
stack position, and an entry can say only one of four things:

| Entry | Meaning | Emitted when pushed |
| --- | --- | --- |
| small constant `k` (fits a field) | the value is `k`; nothing is in a slot | nothing |
| literal constant `c` | the value is in constant slot `c` | nothing at the push; the prologue loaded the slot |
| local `n` | pushed by `LOCAL_GET n` and not yet read; the value is local `n`'s slot | nothing |
| home | the value is in **this position's own slot** | already there |

There is deliberately no entry that says "the value is in some other
position's slot". An earlier draft let `DUP`, `SWAP` and `OVER` edit the
picture for any entry; for a computed value that moved the type from one
position to another while the contents stayed where they were, which no
entry could describe and no image check could see. The rule now:

* **Only constants move in the picture.** `DUP`, `SWAP` and `OVER` of a
  constant entry (small or literal) copy or exchange the entry and emit
  nothing.
* **Everything else moves for real.** `DUP` or `OVER` of a local or home
  entry emits a `MOV` into the new position's own slot, which is then home.
  `SWAP` with a local or home entry on either side first makes both home
  and then exchanges the two slots with three `MOV`s through the temporary
  slot. `DROP` emits nothing and forgets the entry.
* **Literal constants live in constant slots.** Each distinct literal value
  the program pushes (a value too wide for a field) gets one of the `K`
  constant slots, loaded once by a prologue at word 0 (`LOADK32` each). No
  other operation may write a constant slot, so any number of entries can
  refer to one safely, and making a copy home is one `MOV`. A program with
  more than `K` distinct literals loads the rest into the home slot at the
  push (`LOADK32`), where they are ordinary home entries. An operator that
  consumes a literal directly still uses its inline form (`MULK`), and
  needs no slot.
* **Moves are parallel moves.** Whenever several entries are made home at
  once, the sources are local and constant slots and the destinations are
  stack slots, so no destination is another move's source and the order is
  free. The swap is the only cycle, and the temporary breaks it. The
  temporary is dead outside those three words, and no check point falls
  inside them.

An operator pops its entries and emits the form that fits them: `AND` of a
local and a small constant is one `ANDI` reading the local's slot.

The rules that keep the picture honest:

1. **Before a local is overwritten**, every entry that still refers to it is
   first copied to its home slot (`MOV`).
2. **At every jump and every jump target** all entries are made home, so
   every path into a target agrees on where the operands are.
3. **Destination retargeting.** When a result is consumed by a `LOCAL_SET`
   that is the very next instruction, and that `LOCAL_SET` is not a jump
   target, the producer writes the local's slot directly (after rule 1). A
   producer is an operator or a call that returns a value: a call's result
   exists only after the call has succeeded, so writing it straight to the
   local is the same as writing it home and moving it (the prototype does
   this for `gpio.open`). The exception is a call that may wait: its return
   is a check point, a pause there must find the result where the stack
   interpreter has it, so its result always goes home first. Retargeting is
   never applied across any other instruction, so a value computed *before*
   a call is never stored early.
4. **Fusion never crosses a jump target.** `NEZ; JUMP_IF_TRUE` becomes `JNZ`
   on the operand, and `BOOL_TO_U32` emits nothing, only when the second
   instruction is not a jump target.
5. **Counts.** The translator counts instructions since the last counted
   word. That pending count is emitted (in the next jump, call, `HALT` or
   `RETURN`, or as a `COUNT` word) before every jump target reached by
   falling through, and before any field could overflow: whenever the
   pending count plus the next counted word's own count (1, or 2 for a fused
   `NEZ`/jump) would exceed 255, a `COUNT` with the pending count is emitted
   first and the word carries only its own. Tests cover pending counts of
   253, 254, 255 and 256 instructions before a plain and before a fused
   jump. So every path arrives at a target owing nothing, and no count field
   overflows.
6. **The end.** After the last instruction the translator appends `HALT`
   with a count of 0 and the depth there (running off the end of the code
   halts without executing anything), then `TRAP` words.

**Where jump targets are known.** Not from a bitmap. A backward jump's
target is at most 128 bytes behind the jump, so whether the current offset
is a target is known by decoding at most 128 bytes ahead. The pass keeps a
256-bit ring (32 bytes) of "is a target", fed by a lookahead cursor: the same
window `validate` uses for depths.

**Sizes are checked, not assumed.** An earlier draft claimed the image of an
`n`-byte program is at most `n` words and that a jump's word offset fits the
eight bits its byte offset fits. Both are false: constants made home at a
jump emit words that no bytecode byte paid for (thirty `DUP`s of a
`PUSH_U32` before a jump are 37 bytes and, in that draft, 62 words). The
rules are therefore:

* Every emitted jump offset is tested against its field. If it does not fit,
  there is no image (`JumpTooFar`). A long-jump form (the target in a
  literal word) is the alternative if the corpus shows this happens.
* Every emitted word is tested against the cache size. If the image does not
  fit, there is no image (`ImageTooLarge`).
* Forward jumps are patched from a fixed list of pending jumps; if it
  fills, there is no image.

### The image check

After translation, and before the image is marked usable, a second routine
that shares no code with the translator walks the image once. It is the
independent check CLAUDE.md rule 19 asks for; the translator is the
component it distrusts.

| Check | Without relying on |
| --- | --- |
| every operation code is defined, and is not `TRAP` before the terminator | the dispatch default |
| a recorded depth (`a` of a backward `JMP`, `c` of a sleep) is at most `max_stack`; a backward `JZ` or `JNZ` names a stack position; `a` of a forward `JMP` is 0 | the translator's idea of the depth |
| every slot field, in operation words **and in the literal words that name a call's arguments or a close's stack mask**, is below the slot limit | the slot mask |
| no operation after the prologue writes a constant slot; the temporary is written and read only by the three words of a swap | |
| every call, dedicated or bridged, names a capability id in the set `validate` collected from this module's bytecode, and carries exactly the number of arguments the signature table gives that id | the bridge's own test |
| only jump operations carry an offset; every jump with a negative offset has a count of at least 1 | |
| every jump target is inside the image and is the start of an operation, not a literal word | the program-counter mask |
| every jump has a count of at least 1 (it stands for itself) | the zero-count trap |
| the counts of all words sum to the module's instruction count (which `validate` supplies) | the translator's bookkeeping |
| every close mask names only local and stack slots | |
| the image ends with the zero-count `HALT` and at least two `TRAP` words, and every word after them is `TRAP` | |
| a waiting call emitted without its check point (`SLEEP_LAST`, or `BRIDGE` without the check-point flag) is followed, up to the final `HALT`, only by `MOV`, `COUNT`, `LOADK` or `LOADK32`, none of which executes a bytecode instruction that could run past a budget | the translator's knowledge of which call is last |
| the bridge names no id that has a dedicated operation, and no call whose result is bytes; each argument's tag is one its operand accepts, a bytes argument lies in the constant pool and fits a byte buffer, and no other operand takes bytes | the bridge's own tests |
| a `BRIDGE` with a result writes a writable slot; with no result its destination only records the depth, `8` to `8 + max_stack` inclusive (the last is one past a full stack, and is never written) | |

The check proves the image is **well formed**: it cannot leave the frame,
cannot call a capability the module's bytecode does not call, and cannot
loop without counting. It does not prove the image computes what the
bytecode computes. That is the differential test's claim.

A failed check leaves no image, with reason `ImageCheckFailed`, and the
module runs in the stack interpreter. In a test build it is also a test
failure: the translator produced something the checker refused.

### Budget, slices and pauses

This follows BVM27's run engine: the device hands the runtime one slice at a
time, with an instruction limit and a wall-clock limit, and a slice ends
only at a check point or inside an owed sleep.

* **Count.** Every word that can end a straight run carries the count of
  bytecode instructions it stands for (rule 5). The loop subtracts it from
  the slice's remaining count. Arithmetic cannot fault in BVM02 (it wraps),
  so the count is exact wherever the run stops.
* **The counter cannot wrap.** Between two check points every word runs at
  most once (only a taken backward jump repeats code, and it is a check
  point), so at most `255 × image words` are subtracted. The counter starts
  at `limit + H` with `H = 255 × CODE_WORDS`, and "spent" is `counter <= H`.
  This is a rule about the **slice limit**, not the run's budget: a
  run handed slice limits above `u32::MAX - H` uses the stack interpreter,
  decided when the run starts, and nothing is clamped. A run with a huge or
  unlimited total budget, such as an embedded image's, is in the fast form
  as long as its slices are ordinary.
* **Check points** are BVM03's three, with BVM27's tests:

  | Check point | Fast-loop test |
  | --- | --- |
  | slice entry | an owed sleep is continued first; a limit of 0 executes nothing |
  | after a taken backward jump | `counter <= H`; a count of 0 on a taken backward jump is a `TRAP` |
  | after a waiting call returns, **and code remains** | `counter <= H`, or `now_ms.wrapping_sub(slice_start) >= wall_ms`. A waiting call that is the last instruction is not a check point: the run is `Halted`, not `BudgetExceeded`, as in BVM03. The translator knows which calls are last and emits them without the test |

  A slice of one instruction (`slice_instructions = 1`) works: every check
  point then ends the slice.
* **Owed sleeps.** `time.sleep_ms(d)` longer than the poll interval is
  BVM27's owed sleep, kept in the run cursor with the call's source offset,
  and continued at slice entry exactly as in the stack interpreter. The call
  is counted once.
* **A pause rebuilds nothing.** A paused fast run is its frame, left as it
  is, and a cursor the board owns: word index, counter, owed sleep, and a
  copy of the image's whole key (slot index, upload generation, capability
  set, port and translation epoch; see "Where the image lives"). Resuming loads the cursor. The cursor's word index is **trusted state**: the key is compared, the word index is not, so a board must keep the cursor where no host command can write it (work item 5). No tagged stack is built at a
  pause. `HALT` and `RETURN` words carry the stack depth, so a halt's report
  needs no rebuild either.
* **The form never changes during a run.** A run that starts in the fast
  form ends in it, and likewise for the stack interpreter. If the image a
  paused run was started from is discarded, the run ends: under BVM27 a
  commit releases everything the VM holds, so this is the existing rule,
  and the cursor's key is the check that enforces it.
* **The check-point word carries the depth**, so that a pause rebuilds
  nothing:

  | Word that pauses | Where the depth is |
  | --- | --- |
  | backward `JMP` | field `a` (0 in a forward `JMP`) |
  | backward `JZ`, `JNZ` | field `a` is the condition's home slot, `8 + depth` |
  | `SLEEP`, `SLEEP_LAST` | field `c` (a last sleep can still pause, as an owed sleep) |
  | `BRIDGE` with a check point | field `a` is the first argument's home slot; add 1 if the call has a result |

  A backward `JZ` or `JNZ` has no free field, so the translator makes its
  condition home before the jump. **This costs a `MOV` on each lap** of a
  loop whose condition is read from a local, as a counted loop's is: one
  more word in each looping program of the corpus. Work item 5 measures it
  on the boards. The image check bounds these fields; that they are right is
  the differential test's claim, which compares the depth at every pause.
* **Who holds what, as built (step 5.2).** The board owns one
  [`FastForm`](../packages/rust/board-vm-runtime/src/fast/run.rs): the image
  cache and the frame. The **runtime** owns the one paused fast cursor, so
  every run start and every release ends it without a call a board could
  forget. The caller's run cursor carries only that pause's serial number: a
  copy of an older cursor, or a `FastForm` whose frame holds other values,
  resumes nothing. `Runtime::run_module_fast_slice` is the entry: it chooses
  the form when a run starts and runs the stack interpreter otherwise. A
  stack-interpreter entry handed a fast cursor refuses it (a board fault at
  offset `code.len()`) and releases. A **resume** asked for more than
  `u32::MAX - H` instructions runs `u32::MAX - H`: only a background run can
  be resumed, so this only pauses it sooner.
* **Timed slices, as built (step 5.3).**
  `Runtime::run_module_fast_timed_slice` is the timed entry. The slice entry,
  the test after a waiting call and the untimed finish of an owed sleep are
  the stack interpreter's own functions, so the clock is read and the HAL
  slept at the same places in both loops. In a timed slice `SLEEP` hands its
  duration to that test instead of sleeping, `NOW` records its reading as
  one the runtime saw, and a `BRIDGE` naming `time.sleep_ms` or
  `time.now_ms` is a board fault (each has a word of its own). The count used
  by the stopped-clock test is exact at a call, because the call's word takes
  everything pending. `SLEEP_LAST` pauses only when its sleep is owed, and a
  slice resumed there runs its `HALT` even with a limit of 0, as the stack
  interpreter does with nothing left to run. A timed run whose limit leaves
  no headroom starts in the stack interpreter; a paused one is cut to
  `u32::MAX - H`. An error raised outside the loop (a later quantum of an
  owed sleep, or a clock found stopped at slice entry) takes its offset from
  a replay of the pause word.
* **The image must be the running program's.** Every fast entry is told the
  program's slot and upload generation and compares them with the image's
  key. Another program's image is `StaleImage`: a new run goes to the stack
  interpreter, a paused run is over (`CursorInvalidated`). The bytes are not
  hashed: the key's generation changes with every upload.
* **Which loop ran** is recorded by the runtime (`ran_in`): `Fast`, or
  `Stack` with the reason if a fast entry fell back at the start of a run.
  Every run entry clears it first, so an entry that refused before either
  loop leaves no record. **A bench cell labelled fast (step 5.5) reads it
  after every slice and refuses the cell unless it says `Fast`.**
* **What invalidates a saved cursor.** Starting any run (in either form, of
  any slot), any release (BVM22's release table, however it was reached),
  `RESET_VM`, and any write to the cache each invalidate every saved paused
  cursor, by clearing it. A resume compares the cursor's key with the
`CursorInvalidated`
  in its run record. A run in the stack
  interpreter, `release_all` and the fault stop all clear it, inside the
  runtime. A paused
  run whose cursor is gone or does not match is not resumed and not
  restarted: it ends, released, with the typed reason `CursorInvalidated`
  in its run record.

### What a dispatched word may charge

The stuck-clock test and the instruction cap ([BVM27 2.2 and
2.6](BVM27-live-control.md#22-what-ends-a-slice)) both rest on one fact: `n`
counted instructions take at least `n / peak` seconds. A translator breaks
it if a word may charge any number: a loop of `Nop`s would count without
dispatching. So the charge per word is bounded **by construction**
([BVM27 1.7](BVM27-live-control.md#17-composition), item 9, first option).

Each word kind `w` has a static maximum charge `c(w)`, the most
instructions the translator naturally folds into a word of that kind:

| Word | `c(w)` | For example |
| --- | ---: | --- |
| the binary operations | 4 | two pushes, the operation, the `LOCAL_SET` that stores it |
| `GPIO_OPEN` | 4 | pin, mode, call, store |
| `NEZ` | 3 | push, `NEZ`, store |
| `JZ`, `JNZ` | 3 | push, `NEZ`, the jump |
| `GPIO_WRITE`, `GPIO_READ` | 3 | |
| `MOV`, `LOADK`, `LOADK32`, `GPIO_CLOSE`, `SLEEP`, `SLEEP_LAST`, `NOW`, `RETURN` | 2 | a push and its consumer |
| `BRIDGE` | 4 | |
| `COUNT` | `R` = 4 | |
| `JMP`, `HALT` | 1 | |

`R` = 4 is the largest of them.

**The rule.** A *flush segment* is the run of words from the last word that
charged, or from a jump target, through the next word that charges. The
count a segment charges is at most the sum of `c(w)` over its words. Where
the pending count would exceed that, the translator first emits `COUNT`
words, each taking at most what the segment so far allows. No new "no
image" reason exists. Every word of a segment is dispatched whenever its
charging word is (a segment is entered only at its start), and charges are
taken after the instructions they cover, so on any execution

```text
counted instructions  <=  sum of c(w) over dispatched words
cycles                >=  counted instructions · min over w of cycles(w) / c(w)
```

and the peak of a port is

```text
peak = cpu_hz / (min over w of cycles(w) / c(w)),  rounded up
```

A measured rate must come in at or below it.

The **image check** walks the same bound again, over the words alone, and
refuses an image that breaks it: a translator fault cannot publish one.

**What this costs, and who pays.** Ordinary code charges fewer instructions
than its words allow, so it gets no filler. Code made of instructions that
emit nothing (`Nop`, `DUP`, `DROP`, unused pushes) gets one `COUNT` for every
four of them, so such a module needs more of the cache; one that no longer
fits runs in the stack interpreter. (A bytecode jump reaches 128 bytes, so no
loop body grows past a word jump's reach this way.) The corpus images are the
same size with the rule as without it.

The peak is up to `R` times a peak stated per dispatch, and both figures
derived from it grow with it:

- **A stopped clock is found up to `R` times later**: after
  `21 ms · peak` counted instructions, at whatever rate they run.
- **The foreground instruction cap is up to `R` times looser** as a
  backstop. The time cap is unchanged.

Both derived figures must fit a `u32`:
`STUCK_CLOCK_INSTRUCTIONS = 21 · peak / 1000` and
`max_foreground_instructions = 20 · peak` (10 s). The second is the tight
one: it needs `peak <= 214,748,364`. The 21-fold margin between the peak and
the rate at which a working clock could be accused is not spent: it is the
definition of the limit.

**Provisional peak, for the bench images of work item 5.** Until the words
are timed, take 5 cycles as the least any dispatch of this loop can cost (a
load, a mask, a table branch, the branch back), so
`peak = 4 · cpu_hz / 5`:

| | ESP32 | Pico | Uno R4 |
| --- | ---: | ---: | ---: |
| Provisional peak | 192,000,000 | 100,000,000 | 38,400,000 |
| `STUCK_CLOCK_INSTRUCTIONS` | 4,032,000 | 2,100,000 | 806,400 |
| `max_foreground_instructions` | 3,840,000,000 | 2,000,000,000 | 768,000,000 |

It is arithmetic, not a measurement, and no board ships with it: **step 5.5
must replace these with measured, argued figures**. They are far from the
interpreter's (the Uno R4's `STUCK_CLOCK_INSTRUCTIONS` of 806,400 is about
17 times its interpreter figure of 47,250), and the ESP32's
`max_foreground_instructions` of 3,840,000,000 is 89% of `u32::MAX`, so a
higher measured peak there may not fit.

**Fallback, not adopted:** have the stuck-clock test count dispatches instead
of instructions, if the measured dilution proves unacceptable.

### Which dispatch form a build is

- One new `Dispatch` variant for the fast loop, selected by the runtime's
  feature. A fast build can still run a module in the stack interpreter, so
  its peak covers **both** loops: the larger of the two.
- The hash markers cover the fast loop's dispatch, its timed test after a
  call, and the translator's `c(w)` table and `R`, with their own region
  count and hash constant for the fast build.
- Ports stay on `Interpreter1` until the step that enables the feature on a
  board, which changes the feature, `measured_on` and the figure in one
  commit. The measurement before it takes W0's peak again on **both** loops
  with W5's per-call test.
- Nothing on a board may rely on L23 (b) for the fast loop until W9a's
  counted clock exists.

### Faults, and the paths that end a run

* **Only calls fault** in a translated program, and each call's faults are
  the signature table's rows: tested in the table's order (but for the DNS
  hostname exception in "One signature table"), with the same
  kinds. A value-dependent fault whose operand is a constant (`gpio.open`
  with mode 4) is tested by the translator, which then makes no image
  (`CallWouldFault`); one
  whose operand is computed is tested by the operation at run time.
* **Fault offset.** A run-time fault reports the source bytecode offset of
  its call. It is not stored in the image: translation is a pure function of
  the bytes and the image's key, so the board replays the translator in
  counting mode until it has emitted the faulting word. If a replay does
  not reach the target word, or overflows one of its fixed records, the run
  ends with `BoardFault` **at offset `code.len()`**, which is no
  instruction's: it never reports offset 0 and never writes a
  partial stack. A bridged arm takes
  an offset argument for its error; the bridge passes a placeholder, and
  any error the arm returns has its offset replaced by the replayed one
  before it leaves the runtime. No path reports the placeholder; a test
  faults every bridged call and checks the offset.
* **Replay is for two cases only**: a fault's offset (an owed sleep's and a
  stopped clock's included), and a halt whose stack
  is kept. For the second, the replay stops at the halting word, and the
  picture there says for each stack position its single type (the image is
  keepable) and where its value is: its home slot, a constant, or a local.
  The tagged stack is written from that.
* After a fault, or a run that ends over budget, BVM22's release table
  applies as it does to the stack interpreter.

### Capability calls

* **Dedicated operations** for the six calls a tight loop makes
  (`gpio.open/write/read/close`, `time.sleep_ms`, `time.now_ms`): the id is
  resolved at translation, the arguments are slots named in the word.
* **One bridge operation for every other scalar call.** `BRIDGE id` plus a
  literal word naming its argument slots: it writes the arguments, tagged
  from the types the type pass proved, onto the tagged stack, calls the
  stack interpreter's existing call arm for that id, and moves the result
  back into its home slot. Every capability whose signature is scalars and
  handles is therefore in the fast set without a new arm, at the cost of the
  marshalling on that call. Its faults, their order and the operands popped
  are the existing arm's own. For an argument whose set has several members
  the bridge writes the widest member's tag, which the table's tag invariant
  makes indistinguishable. A bridged call that closes its handle operand
  carries the close masks (see "Handles"). Before it calls the arm, the
  bridge tests its id against the board's capability set again, at run
  time; an id the board does not have, or one with no arm, returns a typed
  error (`BoardFault`) and never panics.
* A capability the board's set does not have was refused by `validate`.

### Byte buffers

Bytes do not live in a frame slot. The first version covers the one shape
that needs no slot: `PUSH_BYTES` whose value is consumed as an argument of a
bridge call before any jump target, `LOCAL_SET`, `DUP` or `OVER`. The picture
entry is the constant-pool reference, and the bridge pushes it as today's
`PUSH_BYTES` would. A program that stores bytes in a local, keeps them
across a join, or calls something that returns bytes has no image
(`UsesByteValues`). That is the boundary; the corpus tool measures how many
bus programs fall on each side of it before the bridge's bytes argument is
built.

### Where the image lives

A **fast-image cache**: a fixed static array outside BVM27's program arena,
holding the image of one program slot.

* `arena_need(n) = n`. The arena holds sources only. A slot's source is
  always kept: replay, read-back, `STORE_PROGRAM` and the stack interpreter
  all need it.
* Translation runs inside `PROGRAM_END`, and writes the cache only **after
  the commit's release step has succeeded** and the slot has been assigned.
  A `PROGRAM_END` that is refused (CRC, validation, a failed release)
  therefore changes nothing, the cache included: the image of the program
  that stays loaded is still there (BVM27 L14). The upload commits whether
  or not an image results.
* **The key.** An image is identified by five fields: the slot index, that
  slot's upload generation, the board's capability set, the **port**
  (`max_stack`, `K` and the pin count; a run takes its port from the key, so
  translation and execution cannot disagree about the frame), and a
  **translation epoch** that counts writes of the cache. Any commit to the
  slot and any change of the capability set discards the image.
* **Order of writes.** The key is set to "no image" *before* the first word
  of the cache is written, and is set to the new key only after the image
  check has passed. So at no moment does a valid key describe words that
  are being written or were refused.
* **Widths and wrapping.** The upload generation and the translation epoch
  are 32-bit counters, increased by one with wrapping, and 0 is never a
  valid value (it means "no image"; an increment that would produce 0
  produces 1). Every increment also clears every saved cursor, so a wrapped
  counter can never match a cursor saved 2^32 writes earlier.
* The image holds word indexes, never addresses.
* With several slots (BVM27 W14) the cache holds the image of the slot
  translated last; a `RUN` of another slot translates it first, and the time
  that takes is part of that `RUN`'s first-slice latency.

### When the fast form is not used

| Situation | Reason reported |
| --- | --- |
| The board is built without the feature | `NotBuilt` |
| The module has no backward jump (a straight-line program gains nothing) | `NoLoop` |
| The type pass does not accept | `TypeMismatchPossible`, `TypePassLimit`, `HandleSetNotExact`, `ReturnTypeNotSingle` |
| A constant operand of a call would fault every time it ran | `CallWouldFault` |
| An instruction or call outside the fast set, or bytes held as a value | `OutsideFastSet`, `UsesByteValues` |
| A fixed record overflowed (targets, late targets, pending jumps, join depth) | `TranslatorLimit` |
| The image does not fit, or a jump does not fit | `ImageTooLarge`, `JumpTooFar` |
| The image check refused it | `ImageCheckFailed` |
| The run asks to keep its stack and the image is not keepable; or its slice limits exceed `u32::MAX - H`; or it enters through `run_code` (raw bytes); or its entry stack is not the validated one (for a flagged module: depth 1 **and** the entry value's tag is `handle`) | decided per run |

The form and its reason are a **required, deterministic** result of
translation: a function of the module bytes and the port's constants, the
same on a board and on the virtual board, which runs the same translator.
Tests assert on it. `NotBuilt` is what a board without the feature reports,
so no translator produces it. `OutsideFastSet` is produced only for a module
that does not pass `validate` (the translator validates again): every
instruction and capability of a valid module is in the fast set. Whether it is also sent to the host is an owner question
below.

The feature is a cargo feature of the runtime, chosen by a board crate, as
`hot-path-in-ram` is. The Arduino Uno's port (2 KB of RAM, a 1 KB program
buffer, an 8-slot stack) does not enable it and carries none of its code.

### How this meets BVM22's preconditions

BVM22 keeps every run-time check and lists what must hold before a stack
depth check may ever be removed. The fast form is built only under those
conditions, and adds four of its own.

| Precondition (BVM22, "Run entry state") | How the fast form meets it |
| --- | --- |
| 1. The module passed the board's own `validate`, with the `max_stack` and features the interpreter runs under | Translation is a step of the same `PROGRAM_END` on the same board, after `validate` succeeds; the image's key holds the capability set and `max_stack` |
| 2. The run starts at offset 0 with exactly the validated entry depth | The fast loop is entered only at word 0, under BVM22's entry-depth rule (step 1 of the work breakdown: it is not in the code today). The entry types are fixed: an empty stack, or one `handle` for a module with the persistent-handles flag, whose tagged entry value is copied into slot 8 after the per-run check that its tag is `handle` (depth alone is not enough: a kept `u32` would be read as a handle) |
| 3. A resumed run continues only from a cursor the board saved, for the same module, with the stack untouched | The fast cursor is the board's own and carries the image's key. It is never sent and a host cannot supply one |
| 4. The program bytes have not changed since validation | The key holds the slot's upload generation; a commit discards the image and ends the run. The cache is a private field no protocol command addresses |
| 5. Validator and interpreter take each instruction's stack effect from one table | The signature table. Met today by the validator reading it and tests checking the interpreter's arms against it, row by row; see the note below. The type pass and translator will read it |
| Array accesses bounds-checked or proven in bounds | Every index is masked to a power-of-two array; no `unsafe`; and the image check proves the fields in range without the masks |
| (added) The image is well formed | The independent image check |
| (added) The fast loop computes what the stack interpreter computes | The differential test, which fails closed |
| (added) A stale handle copy cannot match a new handle | Close masks |
| (added) A corrupted image is memory safe | `TRAP` as operation 0 and as fill; total arithmetic; masked indexes; a zero count on a taken backward jump traps; the frame is zeroed per run. **Authority is not bounded for an unchecked or post-check-corrupted image**: its words can name any call the board has, with any slot as argument. What still stands between such an image and hardware is the handle test, the bridge's capability test and the HAL's own pin checks |

Note on precondition 5: the interpreter's arms are still written by hand and
are not generated from the table, and
[BVM22a](BVM22a-feature-slots-and-images.md) keeps them so: BVM22 step 3
compiles the one hand-written `match` per image and does not generate it.
The precondition is met as it is today, by the validator reading the table
and `signature_tests` checking every arm against its row. BVM22a also says
how the fast loop's dedicated operations and the bridge use an image's
feature witnesses.

What stays at run time: the handle test on every call that takes one, every
check the HAL makes, value-dependent faults on computed operands, the budget
and clock tests at every check point, and the board's release rules.

### Why a `match` loop

Stable Rust (1.100.0) has no guaranteed tail calls, so wasm3's shape, in
which each operation jumps to the next, cannot be written. The alternatives:

| Shape | Per operation | Verdict |
| --- | --- | --- |
| `match` on a pre-decoded word, state in locals | one indirect jump; the compiler keeps the program counter, frame pointer and counter in registers | chosen |
| table of function pointers, called from a loop | a call and a return per operation; interpreter state passes through memory or arguments | rejected: on the ESP32 this is the windowed call wasm3 pays for, and on the Pico the `blx`/`pop` pair |
| "top of stack in a register" for the present stack loop | saves one load and store per operation | subsumed: the fast form has no run-time stack |
| removing checks from the present loop only | measured: about 10% | not enough alone |
| operation fields read as four bytes instead of shifts | measured in the prototype: 211 instead of 177 instructions per `toggle` lap on the ESP32, 295 instead of 300 on the Pico | rejected |

## The prototype

`claude/board-vm-fast-proto` (not for merge) adds one file to the bench
firmware: the loop above with 20 operations, and `toggle` and `mix`
translated by hand in two ways. *Folded* applies only operand folding: every
result goes to its home slot and is then moved. *Fused* also applies rule 3
and the `JNZ` fusion: what this document specifies. The loop is placed where
the runtime's loop is placed on each board, calls the same HAL and hooks,
checks handles (open and generation; see "Handles" for what it omits), and
counts instructions with one counter and headroom, as specified. Its
reported instruction count and return value equal the stack interpreter's.

Two notes on the hand translation. In `mix`, one `SHRI` names stack position
0 as its destination where the translator's rule gives position 1; the
operations and their number are the same. And the prototype has no `TRAP`,
no close masks, no kind test and no zero-count test.

### Executed instructions per lap (emulated, as in the breakdown)

| | ESP32 | Pico | Uno R4 |
| --- | ---: | ---: | ---: |
| **toggle** | | | |
| stack interpreter (14 dispatches) | 755 | 911 | 651 |
| fast form, folded (7 operations and the call) | 229 | 387 | 183 |
| fast form, fused (4 operations and the call) | 177 | 300 | 145 |
| wasm3 (8 operations in the loop body) | 240 + 5 window exceptions | 287 | 178 |
| **mix** | | | |
| stack interpreter (29 dispatches) | 1,578 | 1,918 | 1,365 |
| fast form, folded (15 operations, 2 calls) | 490 | 820 | 383 |
| fast form, fused (9 operations, 2 calls) | 390 | 647 | 309 |
| wasm3 (16 operations) | 478 + 18 window exceptions | 571 | 357 |

An ordinary fast operation costs 17 instructions on the ESP32, 29 on the Pico
and 13 on the Uno R4 (the difference between the two translations, divided by
the operations removed), against 36 to 78, 40 to 95 and 30 to 64 for a
bytecode instruction today.

### Measured on the boards

Five trials per cell on each board, through the bench's own `collect`, from
a clean tree at `d4240152c9` of the prototype branch. These are attribution
cells, not a BVM20 run. In every trial the effect sequence and the reported
status, value and instruction count equal the stack interpreter's. Median
CPU cycles between pin effects:

| | ESP32 | Pico | Uno R4 |
| --- | ---: | ---: | ---: |
| **toggle** | | | |
| stack interpreter, embedded (baseline above) | 1,376 | 1,365 | 1,276 |
| fast form, folded | 421 | 593 | 364 |
| fast form, fused | 330 | 471 | 292 |
| wasm3 v0.9.0 | 584 | 587 | 392 |
| ejected C | 61 | 106 | 76 |
| **mix** | | | |
| stack interpreter, embedded | 1,443 | 1,429 | 1,362 |
| fast form, folded | 468 | 590 | 408 |
| fast form, fused | 372.5 | 468 | 322 |
| wasm3 v0.9.0 | 454.5 | 468 | 382 |
| ejected C | 62 | 101 | 78 |

The fused form is 4.2, 2.9 and 4.4 times faster than the stack interpreter on
`toggle`, and at or below wasm3 in all six cells (equal on the Pico's `mix`).
It runs at 1.9, 1.6 and 2.0 cycles per instruction against the stack
interpreter's 1.8, 1.5 and 2.0, so the instruction counts above predicted the
cycles to within about 5%.

What the prototype does not include, and a full implementation must not be
assumed to match until measured: the complete operation set (a larger
`match`), the kind test and the zero-count test on the lap, the clock test
after a waiting call, the translator (which runs at upload, not in the
loop), and the replay on the paths that end a run.

Evidence: `board-vm-bench-runs/fast-interp-proto-d424015`.

## Ranked changes

Savings are per `toggle` lap. Instructions are from the tables above; cycles
are measured on the boards for changes 1 and 2 (the tables above), and instructions times the measured cycles per instruction for change 3.

| # | Change | Instructions saved (ESP32 / Pico / Uno R4) | Cycles saved | RAM | Flash | Removes which run-time work, and what replaces it |
| ---: | --- | --- | --- | --- | --- | --- |
| 1 | **The fast form**: translation at upload to pre-decoded words over untagged slots, operand folding, counted runs, calls bound at upload (the *folded* prototype) | 526 / 524 / 468 | 955 / 772 / 912 (measured on the prototype) | see "RAM, all of it static" | about 25 KB of code, 30 to 35 KB of flash with its read-only data (measured in step 5.4; see "What the code weighs") | Decode (done once at upload); depth, local-index and type checks (proved at upload under BVM22's preconditions); `Result` tests (arms cannot fail); tag traffic; half the dispatches |
| 2 | **Destination retargeting and `NEZ`/jump fusion** (the *fused* prototype) | a further 52 / 87 / 38 | a further 91 / 122 / 72 (measured on the prototype) | none | under 200 bytes | Three dispatches per counted loop; no check involved |
| 3 | **Superinstructions from a corpus**: decrement-and-branch, mask-and-compare, and whatever real SDK output repeats | 17 / 29 / 13 per dispatch removed | about 32 / 45 / 26 each (predicted) | none | tens of bytes each | Dispatches only. Chosen from measured programs, not from the two bench loops |
| 4 | **Pico-specific loop shape**: the Cortex-M0+ has eight easily used registers and the prototype spills the frame pointer and operand fields to the stack on every operation | not measured; the Pico's operation costs 29 against 13 to 17 elsewhere | not predicted | none | none | Nothing; code generation only |
| – | Slimmer call path | none found: 64 to 80 instructions today, and the prototype's bound call is no shorter | 0 | | | The handle test stays |
| – | Smaller `Value` | already done on the stack (8-byte `Slot`); the untagged 4-byte slot is part of change 1 | | | | |

Changes 1 and 2 are one implementation and should land together; they are
separated here because the measurements separate them. Change 1 alone has no
smaller useful part: pre-decoding without the type proof keeps the tags, the
checks and the fallible arms, which are most of the cost.

The measured figures are the prototype's. The specified loop adds, per lap of
`toggle`: the kind compare in the handle test, and the zero-count test on
the taken backward jump. Neither is in the figures.

### RAM, all of it static

Nothing here is on the call stack or on a heap: the Uno R4's main stack is
1 KB. Every working structure of the type pass and the translator is a
field of one static workspace, and the main stack's high-water mark during
`PROGRAM_END` is measured on the Uno R4 with a painted stack before the
feature is enabled there.

| Item | ESP32 | Pico | Uno R4 WiFi (proposal; owner question 1) |
| --- | ---: | ---: | ---: |
| Fast-image cache | 2,048 words = 8,192 | 8,192 | 512 words = 2,048 |
| Frame (added; the tagged stack and locals stay) | 256 | 256 | 128 |
| Workspace: the type pass's records, the picture (8 bytes per stack position), the literal table, pending jumps and labels, and the image check's storage (a bit per cache word of the largest cache, and the 64 capability ids) | 1,224 | 1,224 | 1,224 |
| Fast cursor, image key, form and reason | about 40 | about 40 | about 40 |
| The fast loop itself, where `hot-path-in-ram` places loops in RAM | about 2 KB of instruction RAM, not data RAM | about 2 KB of `.data` | 0 (runs from flash) |
| **Static data RAM added** | **about 9.7 KB** | **about 11.7 KB** | **about 3.4 KB** |
| Arduino Uno | | | none: feature off |

The first implementation measured the workspace at 1,224 bytes on the host
(a test holds it at or below 1,300); the first proposal here, about 500 and
400, did not count the picture's entry size or the check. It is deliberately
all in one static: the image check's bit map and capability list were moved
off the stack into it, and a replay leaves the picture there instead of
returning it, because of the Uno R4's 1 KB main stack. Two things work item 5
must still do: place the workspace in its static without building it on the
stack first, and measure the stack's high-water mark as above. The Uno R4
could take back about 190 bytes by sizing the check's bit map to its 512-word
cache. Sizing the workspace for each port, rather than for the largest, goes
with that painted-stack measurement: the review estimates about 0.8 KB on the
Uno R4.

**Measured in step 5.4** ([BVM27
1.4](BVM27-live-control.md#14-what-each-board-provides) has the table): run-state
RAM of 9,772 bytes on the ESP32 (and 2,837 of instruction RAM), 12,172 on the
Pico and 3,628 on the Uno R4; the workspace is 1,204 bytes on all three. Where
this differs from the table above:

- The loop takes 3.2 KB of the ESP32's IRAM and 2.5 KB of the Pico's SRAM, not
  about 2 KB.
- The frame is 256 bytes on every port; the 128-byte frame proposed for the Uno
  R4 is not implemented, nor is the per-port sizing of the workspace.
- The workspace and `FastForm` constructors are `const`, so a board's statics
  are built at compile time and nothing passes through the stack. Compile-time
  assertions fail any build in which either outgrows its bound (1,300 and 352
  bytes).

### What the code weighs

The first estimate here was 7 to 9 KB of code. On the Uno R4 the code grew by
25,150 bytes:

| Part | Bytes |
| --- | ---: |
| Translator | about 10,070 |
| The runtime's fast methods (entries, slices, pauses, replay, bridge) | about 6,400 |
| `fast::walk`, the type pass | 4,438 |
| `fast::check`, the image check | 3,152 |
| Small parts | about 1,100 |

The estimate was made from the prototype, before the type pass, the check, the
replay, pausing and timed slices existed as this document specifies them; each
is several kilobytes of its own. The review of step 5.4 found no
monomorphised copies, panic machinery or formatting behind the figure, and no
obvious cut. Flash is not scarce on any of the three boards.

### The Uno R4: no fast form for now

Decided in step 5.4. Before it is reconsidered:

- The **stack and heap high-water marks** on the board, for both images: paint
  the stack, and read the top of the heap after a full session.
- The **translator's deepest stack chain**. A static estimate from the built
  code (`stack_depth.py` in the bench) is about 1,060 bytes, more than the 1 KB
  main stack. It is the deepest static path, includes the probe wrapper's
  frame, and counts the C hooks and interrupts as zero ([BVM27
  1.4](BVM27-live-control.md#14-what-each-board-provides)).
- The Uno's **cycles per instruction, fast against stack**, and the **share of
  the corpus that fits a 512-word cache**.

The 1,204-byte workspace is used only while translating, so it is the cheapest
RAM to recover.

BVM27 proposes no arena growth on the Uno R4, which has about 10 KB between
its static RAM and the end of memory for every stack and the core's heap.
The 3.4 KB here is outside the arena and is this document's cost, not
BVM27's. Whether the Uno R4 takes it is owner question 1.

## Verification

The type pass, the translator, the image check and the replay are `no_std`
and take no host service, so all of this runs on the host first (step 3 of
the work breakdown) before any of it is on a board.

1. **Differential, generated, failing closed.** A generator of valid programs
   (the validator's own grammar, biased towards loops, locals, handles and
   calls) and a fuzzer over raw bytes. Every input that validates runs in
   the stack interpreter, in the fast form when it has an image, and as
   ejected C, against the same recording HAL, and the three effect traces
   must be equal. The two interpreters must also agree on status, return
   value, `instructions_executed`, fault kind and offset, stack depth, open
   handles and (for a kept stack) every tag and value.

   The harness fails, not passes, when coverage is missing:

   | Asserted | Why |
   | --- | --- |
   | the fast form ran for at least a stated share of generated inputs | a translator that always answers "no image" would otherwise pass |
   | every fast operation, every dedicated call, the bridge, every fusion and retargeting, `COUNT`, the trailing `HALT`, and every "no image" reason but `NotBuilt` (which no translator can return) was exercised at least once | an untested arm is not a tested arm |
   | every instruction budget from 0 to the run's length, not a sample | budget stops are where counts go wrong |
   | every `HalError` injected at every call index of the program | fault order and operands popped |
   | a full handle table (`ResourceBusy`), stale handles, `DUP`, `SWAP` and `OVER` over every pair of entry kinds (small constant, literal, local, home) with mixed handle and integer types, before a call, before a jump and before a `LOCAL_SET` of a referenced local | the picture |
   | a handle reused after 255 reopens, **once closed by `gpio.close` and once by a bridged closing call**, wrong-kind handles | "Handles" |
   | the persistent-handles entry (one handle on the stack at entry), with and without a kept stack | entry state |
   | L5, slicing independence (BVM27): every slice quantum including 1, wall quantum and clock schedule, sliced fast run against single-slice stack run, traces equal modulo sleep splitting. **The sleep-splitting part stays open until work item 5**: owed sleeps (BVM27 W5) the timed comparison requires the two loops to make the same quanta | pauses |
   | the same suite on a 32-bit target | `usize` is 64 bits on the host and 32 on every board |
   | the same suite at `max_stack` 16 and 32 | the frame, masks and temporary differ by port |
   | programs that keep values on the stack across joins and after dead code | compilers leave the stack empty at joins, so a structured generator alone never tests the translator there |

2. **Negative controls.** Each must be caught by the suite above:
   a type rule weakened (subset replaced by overlap; a local's set not
   propagated to a second pass; the assignment mask ignored; **the
   assignment mask not tested at a backward jump**, caught by the program
   under the accepting conditions, which must get no image and fault in both
   runs); a join that accepts differing stack sets; **`SWAP`, `OVER` or
   `DUP` of a computed value done in the picture only; a copy of a literal
   left referring to a stack slot that is then overwritten; the swap
   sequenced without the temporary** (each caught by programs that shuffle
   a handle and an integer, an integer and a `bool`, and a literal and a
   computed value, then use each where only its own type is accepted); **the close mask removed, and the close
   mask replaced by a scan of the whole frame for an equal value** (the
   second must be caught by a program holding an integer equal to a handle's
   encoding), **each for `gpio.close` and for one bridged closing call**; an
   arm made to depend on an operand's tag within its accepted set; the
   bridge reporting its placeholder offset; the kind test removed; `.max(1)` removed; retargeting allowed
   across a call; fusion across a jump target; a count dropped at a join; the
   trailing `HALT` omitted; the zero-count trap removed; the frame not zeroed
   between runs.
3. **Containment.** Three claims, kept apart.
   *Checked images:* any image the independent check accepts, whatever
   produced it, ends within `limit + 255 × CODE_WORDS` counted instructions
   of each slice, and calls only capabilities the module's bytecode calls.
   *Unchecked images:* a cache filled with random words, run with the check
   bypassed, is **memory safe**: it must not panic and must not touch
   memory outside the frame. The crate has no `unsafe`, so safe Rust's own
   bounds checks enforce this and an out-of-bounds access is a panic the test
   sees. Miri would add nothing the language does not already guarantee here
   and is not required; if `unsafe` is ever added to the fast form, this
   suite must then run under Miri. **Authority is not bounded for an unchecked or post-check-corrupted
   image**: it may open pins and call anything the board has; the test
   asserts only that every such call passed the handle test, the bridge's
   capability test and the HAL's checks. Termination is not claimed either:
   a forward jump can step over any guard and the masked program counter
   wraps, so the random-image harness runs the loop under its own step bound
   and reports an image that reaches it as "did not end", not as a failure. *The wrap guard:* the last word of the
   cache is always `TRAP` and is never part of an image (the usable size is
   `CODE_WORDS - 1`), so execution that only runs forward ends there; the
   deterministic fills "all `COUNT 255`" and "all `ADD`" must each end at the
   guard after one pass over the array, without the counter wrapping.
   Separately, the image check must refuse every random image that is not
   well formed, and every single-field mutation of a valid image that breaks
   one of its rules. "Breaks one of its rules" is judged by a second
   statement of the rules in the test, which must agree with the check on
   every mutation; and each rule has a test of its own that breaks only it.
   The ways to reach the loop with unchecked words exist only under the
   `fast-test-hooks` feature, which is a compile error for a board target.
4. **Staleness.** After a commit to the slot, or a change of capability set,
   the image is gone and a paused run from it has ended. A paused run does
   not survive any other run starting, any release, or `RESET_VM`: it ends
   with `CursorInvalidated`. A cursor whose key differs from the image's in
   any one field (slot, generation, capability set, `max_stack`, epoch) is
   refused. A translation interrupted between its first cache write and its
   image check leaves "no image". A replay forced to fail ends the run with
   `BoardFault`.
5. **Determinism.** The form and reason for every module in the corpus are
   equal on the host, the virtual board and each real board.
6. **Bench.** A full BVM20 run on all three boards, with the fast form on and
   off in the same image.

## Work breakdown

In order. The review's verdict governs it: nothing from step 3's type pass
onward starts until steps 1 and 2 are merged, and the loop (step 5) is not
on a board until step 3's harness is green.

| # | Depends on | Content | Done when |
| --- | --- | --- | --- |
| 1 | — | **BVM22 step 1**: the run entry-depth rule, release on every run path, validation on every slot load. Precondition 2 is false in today's code without it | BVM22's P2, P9, P10 and their negative controls |
| 2 | 1 | **The typed signature table**: one generated table of operand sets, results, value-dependent faults with operands popped, handle kinds and "returns at once", for all 33 instructions and every capability. The stack interpreter's arms are generated from it or checked against it. No behaviour change | The interpreter's existing tests; a test per table row that the interpreter raises that fault with that many operands popped |
| 3 | 2 | **Host only**: the `no_std` type pass, translator, image check and replay, with a host model of the fast loop; the fail-closed differential harness; and a **corpus tool** that runs them over the bytecode programs the repository has and reports, per program, form and reason, passes used, words per byte, record high-water marks, and jumps that did not fit | Verification 1 to 5 on the host; the corpus report |
| 4 | BVM27 W1 | **BVM27 W5**: slice limits, the clock test at check point 3, owed sleeps, in the stack interpreter. It edits the loop the fast loop must mirror, so it lands first | BVM27's L5 and L7 |
| 5 | 3, 4 | **The fast loop and the bridge call** in the runtime, behind the cargo feature; the cache; the per-run choice of form; the cursor; the workspace sized per port, with the Uno R4's painted-stack measurement (about 0.8 KB estimated there; see "RAM, all of it static") | Verification 1 to 5 with the real loop, on the host and on the virtual board |
| 6 | 5, BVM27 W3 | **BVM27 W15**, as amended below: translation inside `PROGRAM_END`, `arena_need(n) = n`, the form and reason, `end_timeout_ms` with translation included | BVM27's L1 and L2 with the translator |
| 7 | 6 | **A full BVM20 run** on the three boards, fast form on and off; BVM03's and BVM20's tables rewritten from it | The run's evidence |

**Work item 5, in steps.** 5.0, the charge bound above; 5.1, the depth in
check-point words; 5.2, the loop in the runtime, passing the differential
suite, with the host model removed in a following commit; 5.3, timed slices,
with negative controls of their own in a mutant script (a last sleep still
pauses when owed, every waiting call has its test after it, the count is
exact in the middle of a block); 5.4, per-port sizes, with the
fast build's run-state RAM recorded in [BVM27
1.4](BVM27-live-control.md#14-what-each-board-provides); 5.5, bench images and
measurements on the three boards; 5.6, the feature on in the board crates (the
ESP32's and the Pico's; see "The Uno R4: no fast form for now").

**Step 5.5 embedded profiling images.** The ESP32 and Pico BVM20
embedded bench may opt in with `BVM_BENCH_EXTRA_FEATURES=embedded-fast`.
The Uno R4 remains on the stack interpreter pending its memory gate. The
embedded module is parsed and validated, then translated into the checked
static image cache at boot. The cache, frame and translator workspace are
static. The trial clock brackets the normal untimed runtime slice. After
the clock stops, the bench releases what the slice kept and checks the
runtime's recorded route. A refused translation, a missing route, a stack
fallback, or a failed release refuses the collection. Every accepted trial
includes `ran_in=fast` in its sealed trace. Analysis requires that field
for a fast build, and the boot feature list must agree with the footprint.
The footprint records both dispatch functions. The linked image must place
the fast loop in ESP32 instruction RAM or Pico SRAM. The feature-off embedded build remains
the stack baseline. These profiling images are an initial measurement
entry point. Step 5.5 still requires the fallback control in the fast
build, and its timed peak measurements and stack-depth gates still apply.

**Canonical fast form.** The shared runtime pools small GPIO-write and
sleep operands after assigning the wide constants. The dispatch loop
specializes each binary operand form. It handles an adjacent count, a
countdown branch, or a write followed by sleep while keeping the original
image words, jump targets, charges, and fault and pause locations. GPIO
mode decoding still checks the mode, stack capacity, and resource
ownership in the original order. Closing a handle touches only the named
aliases whose full handle identities match.

An independently checked translation of an immutable embedded module can
record a zero-depth retained exit. The witness names its exact code and
constant-pool slices, flags and maximum stack, image key, cache size and
exit word. Execution still checks the actual depth and returned value.
Nonempty exits, absent witnesses and mismatches follow the ordinary
replay. Borrowed modules, including admitted live uploads, use ordinary
replay. A device with the fast feature and an attached cache translates
the validated program at `PROGRAM_END`. Its single program slot stays
immutable until the next successful `PROGRAM_BEGIN`, and the device
invalidates the previous cache before any overwrite. A fresh upload
generation and the cache's translation epoch distinguish successive
uses of the same storage. A translator refusal leaves the admitted
program available to the stack interpreter.

An untimed foreground RUN with a positive instruction budget can select
the checked image. The device preserves the stack route for background
requests, requests with a time budget, and any runtime fast refusal.
The admission and RUN response formats are the same. A port may inject
a cycle counter and read back the elapsed translation-and-check cycles
for the most recent admitted upload. The measurement also records the
time a refused translation took. It does not change the program's
admission result.

The linked image records the dispatch loop and jump-table placement.
Ports choose their own memory regions and GPIO hardware implementation.
The shared fast dispatch form has its own source fingerprint. A production
port may select timed fast execution only when its measured dispatch form
matches exactly, including the meter and placement settings. This revision
has no matching production calibration yet. Host tests exercise timed
execution using their own clock models and limits.

**What 5.5 also measures.** The speed of the **fallback** stack interpreter in
a `FastLoop1` build, against a build without the feature: adding the fast form
changes how the interpreter is compiled (step 5.4 saw its loop and `call`
change size), and a program with no image must not have become slower. The
stack depth of translation and of a run, on each board.

**What item 5 owes because of W5**, from its review:

- **The peak.** The fast loop is a new dispatch form, so it adds a
  `Dispatch` variant and states a minimum cost per counted instruction or a
  new peak ([BVM27 1.7](BVM27-live-control.md#17-composition), item 9).
  `COUNT` and the fused words are the hazard: each charges several
  instructions, or charges for none that ran.
- **A last sleep still pauses as owed.** `SLEEP_LAST` has no check point for
  the budget, but a sleep longer than the poll interval must still end the
  slice with the sleep owed.
- **W0's peak figures are measured again**, with the test W5 added to every
  capability call in the loop.

Measurements that belong to BVM27's W0 and are needed here: translation time
per byte of bytecode on each board (it sets `end_timeout_ms` and, with
several slots, the first-slice latency of a `RUN`), the main-stack
high-water mark during `PROGRAM_END` with a painted stack, and static RAM and
flash with the feature on and off.

## The corpus, as built

There is no Python or TypeScript compiler to bytecode in this repository:
those SDKs are clients that send the host crate's modules. The corpus is
therefore the bench workloads, the golden modules of the host and client
crates, and the modules of the BVM26 D1 sensor drivers (read from their
conformance transcripts). It is checked in, each program named by a hash of
its bytes, and a test regenerates and compares it.

The two D1 driver modules that loop get no image (`UsesByteValues`). Their
poll loop is scalar; what refuses them is the end of the module, where
`i2c.transfer` returns bytes that go straight to `RETURN_TOP`. **A share-of-
programs item, not a prerequisite:** allow a bridged bytes result that is
consumed by the very next `RETURN_TOP` or `DROP`. It is not urgent because
those loops are bound by the I2C bus, not by the interpreter.

It is small, and mostly hand-written test programs. What it **blocks** is
freezing the fixed limits (cache size, record counts, pass count, the need
for a long jump) and making any claim about the share of real programs that
run fast. It does **not** block work items 4 and 5.

## Amendments this needs in BVM27

BVM27 section 1.7 states the contract it expected from this document. Under
the cache design four items and two sections change. They are listed here
for BVM27's author; this document does not edit that file.

| BVM27 | Says | Becomes |
| --- | --- | --- |
| 1.7 item 1 | `arena_need(total_len)` bounds source and image together | `arena_need(n) = n`. The image is not in the arena |
| 1.7 item 2 | Translation into reserved arena bytes after the source; a translation failure is a validation failure and discards the upload | Translation into the fast-image cache. "No image" is a legal outcome: the upload commits and the module runs in the stack interpreter. Only `validate` refuses an upload |
| 1.7 item 3 | The image is position independent within the arena because packing moves it | The image is not moved by packing. It holds word indexes, not addresses, in any case |
| 1.7 item 4 | A slot records source length and image length; the source may be dropped without `stored_programs` | A slot records its source length and an upload generation. The source is always kept. The cache records which slot and generation its image is for |
| 1.4 | `A`, `M` and `atomic_replace_bytes` depend on `arena_need`; "if BVM25's image is larger than its source, the Uno R4's `M` falls below 4,096" | With the identity they are BVM27's "today" figures: 16,384 / 8,192 / 8,192 on the ESP32 and Pico, 4,096 / 4,096 / 0 on the Uno R4. The RAM table gains this document's rows as a separate, non-arena cost |
| 1.7, several slots (W14) | not addressed | The cache holds one slot's image. A `RUN` of a slot whose image is not cached translates first; that time is added to the `RUN`'s first-slice latency and to the host's computed deadline |

Items 5 (source offsets in errors and reports), 6 (`end_timeout_ms` includes
translation), 7 (the virtual board runs the same translator) and 8 (sequenced
with W5) stand as BVM27 has them.

## Owner questions

Each states the proposal the design above is written to.

1. **Uno R4 RAM.** The fast form costs the Uno R4 about 3.4 KB of static RAM
   outside the arena, of the roughly 10 KB it has left for all stacks and the
   core's heap. *Proposed:* take it, with a 512-word cache, only if the
   painted-stack measurement shows at least 4 KB still free at the worst
   point of `PROGRAM_END` and of a run; otherwise the Uno R4 ships without
   the feature and stays at today's speed. *Step 5.4:* no fast form on the
   Uno R4 for now; "The Uno R4: no fast form for now" lists what is needed
   first.
2. **Cache or arena.** The image could instead live in BVM27's arena beside
   its source, which lets a board with several slots hold several images but
   makes the image size part of what an upload must reserve, and makes "no
   image" depend on what else is loaded. *Proposed:* the cache. One image,
   fixed size, `arena_need` stays the identity, and nothing about uploads
   depends on the translator.
3. **Is the form reported to the host?** It is a required, deterministic
   field on the board either way. *Proposed:* yes: the `PROGRAM_END`
   acknowledgement and `RUN_STATUS` carry the form and the reason, as
   diagnostics a client may show ("running in the stack interpreter: uses
   byte values"). No client behaviour may depend on it.
4. **What "equivalent" means.** Tag-exact equality of every leftover stack,
   or equality of what a host can observe? *Proposed:* host-observable,
   where observable includes anything a later run can read. That is: status,
   return value, instruction count, fault kind and offset, stack depth, open
   handles and the effect trace always; and the kept stack, tag for tag,
   whenever a run keeps it. The stack a run leaves when it faults or runs
   out of budget is released by BVM22's rules and is not rebuilt.

## Open questions

1. **Cache size and the fixed record counts.** 2,048 and 512 words, 16 live
   targets, 8 late targets, 16 pending jumps, joins at most 4 deep, 4 passes:
   all proposals until the corpus tool has run over real SDK output.
2. *(Closed.)* Types that merge: a type is a set, joined by union; see
   "Types".
3. *(Closed.)* Byte buffers and other capabilities: the bridge call covers
   every scalar signature and constant bytes arguments; bytes held as values
   stay in the stack interpreter. The corpus tool says how much that leaves.
4. **The Pico.** Its fast operation costs 29 instructions where the others
   cost 13 to 17. Restructuring the loop for the M0+ is unmeasured.
5. **Replay cost.** Linear in program size, on a fault and on a halt that
   keeps its stack. Measured with translation time in W0.
6. **A long-jump form.** Needed only if the corpus shows `JumpTooFar`.
7. **The ESP32's cycles per instruction.** About 1.8, from RAM. Which
   instructions take the extra cycles has not been separated; it bounds what
   any loop shape can reach.
8. **`pulse`.** Its gap is dominated by the return from a sleep. The fast
   form should not change it; the bench will say.

## Review record

An adversarial review of the first draft (commit `d190fbf012`) found the
measurements and the loop sound and the proof incomplete. Its five probes
were run again for this revision against the runtime at `e4e3012717` and
behave as the review says. A second round, on `8aad33cb84`, added a sixth
probe (also run here: the stack interpreter faults with `TypeMismatch` at
offset 11 on the path that skips the assignment). What changed:

| Finding | Was | Now |
| --- | --- | --- |
| B1. The type rule refused all three bench workloads | one exact type per local per point; a loop counter is `u16` then `u32` | types are sets; locals flow-insensitive with an assignment mask; late targets; see "Types" |
| B2. A stale handle copy after the generation wraps | closing cleared only the table entry | close masks from the type pass; kind test; `.max(1)`; see "Handles" |
| M1. "At most `n` words" and "the offset fits" were false | relied on | literal constants made home once; `COUNT` at joins and every 255; every offset and the size checked |
| M2. Storage | an array sized by a ratio; source perhaps dropped | a fixed cache outside the arena; source always kept; "no image" legal |
| M3. Slicing | pauses rebuilt a tagged stack by replay | BVM27's check points, owed sleeps, slice of 1; a pause rebuilds nothing; retargeting only onto the next instruction |
| M4. No signature table | assumed | step 2 of the work breakdown, before any translator |
| M5. Containment | masks only | `TRAP` as operation 0 and fill; the image check; the zero-count trap; frame zeroed per run |
| M6. The differential test could pass vacuously | "must agree" | fails closed; see "Verification" |
| M7. RAM | a transient bitmap; the frame counted as a replacement | all static; a 32-byte ring; the frame and the loop counted as additions |
| M8. Coverage of real programs | GPIO and time only | the bridge call; no image for programs without a loop; translation time measured |
| Round 2, M-A. The assignment mask was not tested at a backward jump | a target kept its fall-through mask; a backward jump with fewer locals assigned was accepted | accepting condition 3; negative control with the catching program |
| Round 2, M-B. A close through the bridge did not rewrite the frame's copies | only `gpio.close` carried masks | "closes its handle operand" in the signature table; bridged closes carry the masks |
| Round 2, stated | | the 255 flush before a word's own count; the tag invariant of the table, tested; the bridge's placeholder offset; calls as producers for retargeting |
| Security review, M1. The picture could separate a type from its contents | `DUP`, `SWAP`, `OVER` edited the picture for any entry; literal copies referred to a stack slot | only constants move in the picture; everything else is a real `MOV`; literals live in constant slots loaded by a prologue; the swap uses a temporary |
| Security review, M2. Image and cursor keys | generation, capability set, `max_stack` | plus slot index and translation epoch, in the key and the cursor; key cleared before the first cache write and set after the check; every run start, release and reset clears saved cursors; `CursorInvalidated`; widths and wrap rule stated |
| Security review, M3. Containment of authority | "a corrupted image is contained" | the image check ties every call to the ids `validate` collected and checks literal-word fields and arity; the bridge re-tests the capability set; the claim is "memory safe; authority not bounded for an unchecked or post-check-corrupted image"; the check proves well-formedness, not equivalence |
| Security review, L1 to L4 | | the jump base defined, every non-forward jump a check point; flush when pending plus own count would exceed 255, tested at 253 to 256 with fusion; total arithmetic on image-supplied values and a step bound in the random-image harness; the closing-arm invariant, tested |
| Security review, I1, I2 | | a failed replay ends with `BoardFault`; the clock test uses `wrapping_sub` |
| Round 2, minor | | termination claimed for checked images only, with a wrap guard and deterministic fills; a waiting call is a check point only when code remains; headroom applies to the slice limit; the cache is written after the commit's release; the flagged entry's tag is tested |
| Minor | | counter headroom without clamping; the image keyed on the capability set; the form fixed per run; form and reason required and deterministic; the trailing `HALT`; fusion not across a target; the wording on `validate`, on wasm3's operation count, on the prototype's slot naming and on the program-counter mask |

## Reproducing

Everything below is at `e4e3012717` unless a branch is named.

* **Baseline.** The bench README's procedure: `bench.py <board> <port>
  <run-dir> --trials 30 --edits 10`, then `record_env.sh` and `analyze.py`.
* **Breakdown.** Build each embedded image with `build.sh`, adding
  `RUSTFLAGS="-C debuginfo=2"`; trace `bench_workload` in an instruction-level
  emulator with `port_pin_write`, `port_pin_read`, `port_pin_mode` and
  `port_delay_ms` stubbed and the cycle-counter reads marked; cut a lap
  between consecutive marks; attribute by `addr2line -i`. The emulators and
  scripts used here were written for this measurement and are not in the
  repository; packaging them with the bench is a follow-up.
* **The review's probes.** Six tests against the runtime at `e4e3012717`:
  a local whose type depends on the path (`TypeMismatch` on the second lap),
  a stale handle after 255 reopens, constants made home outgrowing their
  bytes, `gpio.open` with mode 4, a bottom-tested loop, and a backward jump that
  arrives with a local unassigned. They belong in
  the runtime's test suite with step 2.
* **Prototype.** On `claude/board-vm-fast-proto`: `BVM_BENCH_FASTPROTO=fused`
  (or `plain`, the *folded* translation) in the environment of
  `build.sh <board> embedded <workload> <out>`, then `flash.sh` and
  `bvm-bench collect <board> <port> embedded <workload> 5 <file>`.
