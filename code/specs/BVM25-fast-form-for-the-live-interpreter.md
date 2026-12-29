# BVM25 — A fast form for the live interpreter

**Status:** draft design with measurements, 2026-12-28. Not yet reviewed. Nothing in this
document is implemented in the runtime. The measurements are of the runtime at
commit `e4e3012717` and of a hand-translated prototype of the proposed loop
that lives only on the bench branch `claude/board-vm-fast-proto`.

Related: [BVM02](BVM02-board-vm-bytecode-ir.md) (the bytecode, which this
document does not change), [BVM03](BVM03-board-vm-rust-runtime.md) (the
runtime and its instruction budget), [BVM20](BVM20-interactive-to-native-benchmark.md)
and [BVM21](BVM21-board-vm-against-on-board-interpreters.md) (the bench and
the other interpreters measured with it), and BVM22 (static capability
tables), whose "Run entry state" section lists what must hold before a
run-time stack check may be removed.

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
about 1.8 times as many dispatches per lap as wasm3 (14 against 8 on `toggle`)
and each costs two to four times as many machine instructions, because every
instruction decodes its operands from bytes, moves tagged 8-byte slots
through a bounds-checked stack, tests the tags, and returns a `Result` that
the loop tests again. The capability call and the pin write are not the
difference.

The short answer to the second: translate the validated program, on the
board, at upload, into fixed-width operations over a frame of untagged slots,
and prove at the same moment what the interpreter checks today on every
instruction. A prototype of that loop, written in safe Rust and measured on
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
comes out of `clang -O2`, so the arithmetic is already folded. `toggle`'s lap
is 8 operations against Board VM's 14, and `mix`'s is 16 against 29.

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

* The gap is the product of two factors: 14 dispatches against 8, and 36 to
  78 instructions per dispatch against 10 to 22.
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
  host                         board, at upload                      board, at run
  ----                         ----------------                      -------------
  BVM1 bytecode  --frames-->   validate (as today)
  (unchanged)                  type pass  ----- no proof ------>     stack interpreter
                               translate  ----- does not fit -->     (as today)
                                    |
                                    v
                               fast form in RAM  -------------->     fast loop
```

The bytecode format, the protocol, the validator's verdicts and every report
a host can read are unchanged. The fast form is private to the board: it is
never sent, stored in a module slot, or read back. Ejection reads the
bytecode and is not affected. The stack interpreter stays in the runtime; it
is what runs when the fast form cannot be used, and it is the reference the
fast loop is tested against.

### The frame

One array of untagged 32-bit slots holds everything a run computes with:

```text
  slot  0 .. 7                  the eight locals
  slot  8 .. 8 + max_stack-1    operand stack position 0, 1, 2, ...
  the rest, to a power of two   unused (always zero)
```

`max_stack` is 32 on the ESP32 and Pico and 16 on the Uno R4, so the frame is
64 or 32 slots: 256 or 128 bytes. Today's stack and locals are 8-byte slots:
320 and 192 bytes.

A stack position is a fixed slot. There is no stack pointer at run time: the
validator already computes the depth before every instruction, so the
translator knows which slot each operand is in and writes that slot's number
into the operation.

A slot has no tag because its type is known when the program is translated
(see "The proof at upload"). A `bool` is 0 or 1, a `u8` or `u16` is
zero-extended as it is in today's slots, an `i16` is sign-extended, and a
handle is its 32-bit encoding.

### The operation word

Every operation is one 32-bit word, optionally followed by one literal word:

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
| `ADD a b c` | `slot[a] = slot[b] + slot[c]` (wrapping, as today) |
| `ANDI a b c` | `slot[a] = slot[b] & c` |
| `LOADK a imm16` | `slot[a] = imm16` |
| `MULK a b` + literal | `slot[a] = slot[b] * literal` |
| `JNZ a n off` | count `n` instructions; if `slot[a] != 0`, jump `off` words, and if `off` is negative this is a budget check point |
| `GPIO_WRITE a b n` | count `n`; check handle `slot[a]`; write level `slot[b]` |

The loop reads a word and matches on its low bits:

```text
  loop {
      let word = code[pc & (CODE_WORDS - 1)];
      pc += 1;
      match word & OP_MASK {
          ADD  => s[a] = s[b].wrapping_add(s[c]),
          ...
      }
  }
```

Every slot number is masked to the frame's size and the program counter to
the code array's size, both powers of two. In safe Rust that removes the
bounds check without `unsafe`: the compiler can see the index is in range.
It also means a wrong translation cannot read or write outside the frame.
`OP_MASK` covers a power of two and every value has an arm, so the dispatch
needs no range test either.

### The translator

One forward pass over validated bytecode, keeping a compile-time picture of
the operand stack. Each entry of the picture says where that operand
currently is:

| Entry | Meaning | Emitted when pushed |
| --- | --- | --- |
| constant `k` | the value is known | nothing |
| local `n` | the value is local `n`, unread | nothing |
| home | the value is in the stack position's own slot | already there |

`PUSH_*`, `LOCAL_GET`, `DUP`, `SWAP`, `OVER` and `DROP` only edit the picture
and emit no operation. An operator pops its entries and emits the form that
fits them: `AND` of a local and a small constant is one `ANDI` reading the
local's slot directly. `toggle`'s six instructions before its `CALL` become
two operations.

Three rules keep the picture honest:

1. **Before a local is overwritten**, every entry that still refers to it is
   first copied to its home slot (`MOV`).
2. **At every jump and every jump target** all entries are made "home", so
   every path into a target agrees on where the operands are. The jump
   targets are known before the pass begins: the validator marks them in a
   bitmap of one bit per code byte (1 KB transient for an 8 KB program).
3. **A value that is produced only to be stored** goes straight to its
   destination: `... SUB; LOCAL_SET 1` emits one `SUBI` whose destination is
   local 1's slot, when rule 1 permits.

Two fusions are in the first version because the bytecode a compiler emits
for a counted loop always contains them: `NEZ; JUMP_IF_TRUE` becomes `JNZ` on
the operand itself, and `BOOL_TO_U32` emits nothing (a `bool` slot is already
0 or 1). Others wait for a corpus (see "Ranked changes").

Every bytecode instruction emits at most one word (`PUSH_U32` two, for five
bytes), so the fast form of a program of `n` bytes is at most `n` words, and
a jump's offset in words is no larger than its offset in bytes and fits the
same signed 8 bits. Forward jumps are patched when their target is reached.
`toggle` (42 bytes of code) translates to 13 words and `mix` (98 bytes) to 30.

### The proof at upload

The stack interpreter checks three things on every instruction that the fast
loop does not: that the stack is deep enough and not too deep, that a local's
index is in range, and that each operand has a type the instruction accepts.
The fast form may be built only when all three are proved for every path.

* **Depth** is what `validate` proves today.
* **Local indexes** are constants in the bytecode; the translator checks each
  once.
* **Types** need a new pass, run with the translation: for each stack
  position and each local at each instruction, one of `bool`, `u8`, `u16`,
  `u32`, `i16`, `handle`, `unit`. Straight-line code is typed as it is
  walked. At a jump target every incoming path must give every live position
  and every local the same type; a backward jump is checked against the types
  recorded when its target was passed. Locals start as `unit`, as a fresh run
  leaves them. A capability call's argument and result types come from the
  same table the stack interpreter's call arms are generated from.

If the proof fails (types that differ between paths, an operand of the wrong
type, any instruction outside the fast set), the program is not refused. It
runs in the stack interpreter exactly as today, which reports the type fault
if and when the faulty instruction executes. The type pass never changes
whether a program is accepted or what it does.

The first version does not translate programs that use byte buffers
(`PUSH_BYTES` and the calls that take or return bytes): their slots live in a
side table with its own lifetime rules. Such programs run in the stack
interpreter.

### How this meets BVM22's preconditions

BVM22 keeps every run-time check and lists what must hold before a stack
depth check may ever be removed. The fast form is built only under those
conditions, and adds two of its own.

| Precondition (BVM22, "Run entry state") | How the fast form meets it |
| --- | --- |
| 1. The module passed the board's own `validate`, with the `max_stack` and features the interpreter runs under | Translation is a step of the same upload on the same board, after `validate` returns success, using the same constants |
| 2. The run starts at offset 0 with exactly the validated entry depth | The fast loop is entered only at word 0, under BVM22's entry-depth rule. The entry types are fixed: an empty stack, or one `handle` for a module with the persistent-handles flag. Any other entry state runs in the stack interpreter |
| 3. A resumed run continues only from a cursor the board saved, for the same module, with the stack untouched | A paused fast run's cursor is the board's own (word index, budget remaining, translation generation). It is never sent and a host cannot supply one |
| 4. The program bytes have not changed since validation | The fast form carries the upload generation of the bytes it was made from. Any write to the program buffer discards it. The fast code array is a private field no protocol command addresses |
| 5. Validator and interpreter take each instruction's stack effect from one table | The translator and the type pass take stack effects, operand types and result types from that same table |
| Array accesses bounds-checked or proven in bounds | Every index is masked to a power-of-two array; no `unsafe` |
| (added) The fast loop computes what the stack interpreter computes | Differential test: every program a generator can produce and every fuzzer input that validates runs in both, and status, return value, instruction count, fault offset, stack and effect trace must be identical |
| (added) A wrong translation is contained | Masked indexes confine it to the frame; the handle check and the HAL's pin checks still run on every call |

What stays at run time: the handle check on every capability call, every
check the HAL makes, the budget at every check point, and the board's
release rules when a run ends.

### Budget, instruction count and faults

A host can observe `instructions_executed`, the offset of a faulting
instruction, and where a budget stops a run. All three stay exact.

* **Count.** The translator knows how many bytecode instructions each
  straight run stands for. Every operation that can end a run of
  instructions (a jump, a call, a halt, a return) carries the count of
  bytecode instructions since the previous such operation, itself included.
  The loop subtracts it from the remaining budget. Arithmetic cannot fault in
  BVM02 (it wraps), so between two counted operations nothing can stop the
  run and the count is exact wherever the run ends.
* **Check points** are the three BVM03 defines: slice entry, a taken backward
  jump, and the return of a call that may have waited. The fast loop tests
  the budget at exactly those, so a run that exhausts its budget stops at the
  same instruction with the same count.
* **Fault offset.** Only a capability call can fault in a translated program.
  The offset is not stored: translation is a pure function of the bytes, so on
  a fault the board replays the translator in counting mode until it has
  emitted the faulting word, and reads the bytecode offset there. The same
  replay rebuilds the tagged stack when a run halts, pauses or faults: the
  type of every position at that point is in the translator's picture
  there, and so is where its value is: its home slot, a constant, or a local
  that rule 1 guarantees has not been overwritten. This costs time only on
  the paths that end a run.

### Capability calls

A call's id is resolved when the program is translated: each capability the
fast set supports has its own operation, so there is no id match at run time.
Its arguments are slots named in the word. The handle check is unchanged. A
call the fast set does not cover makes the whole program run in the stack
interpreter; the first version covers GPIO and time, which are the calls a
tight loop makes.

### When the fast form is not used

| Situation | What runs |
| --- | --- |
| Type proof fails, or an instruction or call is outside the fast set | stack interpreter |
| The program uses byte buffers | stack interpreter |
| The translated program does not fit the board's fast code array | stack interpreter |
| A run entered through `run_code` (raw, unvalidated bytes) | stack interpreter |
| The board is built without the feature | stack interpreter |

The choice is made once per upload and is not visible to the host, except as
speed. A board may report which form is active in a diagnostic field; nothing
depends on it.

The feature is a cargo feature of the runtime, chosen by a board crate, as
`hot-path-in-ram` is. The Arduino Uno's port (2 KB of RAM, a 1 KB program
buffer, an 8-slot stack) does not enable it and carries none of its code.

### Why a `match` loop

Stable Rust (1.100.0) has no guaranteed tail calls, so wasm3's shape, in
which each operation jumps to the next, cannot be written. The alternatives:

| Shape | Per operation | Verdict |
| --- | --- | --- |
| `match` on a pre-decoded word, state in locals | one indirect jump; the compiler keeps the program counter, frame pointer and budget in registers | chosen |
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
checks handles, and counts instructions as specified. Its reported
instruction count and return value equal the stack interpreter's.

### Executed instructions per lap (emulated, as in the breakdown)

| | ESP32 | Pico | Uno R4 |
| --- | ---: | ---: | ---: |
| **toggle** | | | |
| stack interpreter (14 dispatches) | 755 | 911 | 651 |
| fast form, folded (7 operations and the call) | 229 | 387 | 183 |
| fast form, fused (4 operations and the call) | 177 | 300 | 145 |
| wasm3 (8 operations) | 240 + 5 window exceptions | 287 | 178 |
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
`match`), the translator (which runs at upload, not in the loop), and the
replay on the paths that end a run.

Evidence: `board-vm-bench-runs/fast-interp-proto-d424015`.

## Ranked changes

Savings are per `toggle` lap. Instructions are from the tables above; cycles
are measured on the boards for changes 1 and 2 (the tables above), and instructions times the measured cycles per instruction for change 3.

| # | Change | Instructions saved (ESP32 / Pico / Uno R4) | Cycles saved | RAM | Flash | Removes which run-time work, and what replaces it |
| ---: | --- | --- | --- | --- | --- | --- |
| 1 | **The fast form**: translation at upload to pre-decoded words over untagged slots, operand folding, counted runs, calls bound at upload (the *folded* prototype) | 526 / 524 / 468 | 955 / 772 / 912 (measured) | code array (below); frame is smaller than today's stack | about 4 to 6 KB: loop about 2 KB for the full set, translator and type pass about as much as `validate` (2 KB) each | Decode (done once at upload); depth, local-index and type checks (proved at upload under BVM22's preconditions); `Result` tests (arms cannot fail); tag traffic; half the dispatches |
| 2 | **Destination retargeting and `NEZ`/jump fusion** (the *fused* prototype) | a further 52 / 87 / 38 | a further 91 / 122 / 72 (measured) | none | under 200 bytes | Three dispatches per counted loop; no check involved |
| 3 | **Superinstructions from a corpus**: decrement-and-branch, mask-and-compare, and whatever real SDK output repeats | 17 / 29 / 13 per dispatch removed | about 32 / 45 / 26 each (predicted) | none | tens of bytes each | Dispatches only. Chosen from measured programs, not from the two bench loops |
| 4 | **Pico-specific loop shape**: the Cortex-M0+ has eight easily used registers and the prototype spills the frame pointer and operand fields to the stack on every operation | not measured; the Pico's operation costs 29 against 13 to 17 elsewhere | not predicted | none | none | Nothing; code generation only |
| – | Slimmer call path | none found: 64 to 80 instructions today, and the prototype's bound call is no shorter | 0 | | | The handle check stays |
| – | Smaller `Value` | already done on the stack (8-byte `Slot`); the untagged 4-byte slot is part of change 1 | | | | |

Changes 1 and 2 are one implementation and should land together; they are
separated here because the measurements separate them. Change 1 alone has no
smaller useful part: pre-decoding without the type proof keeps the tags, the
checks and the fallible arms, which are most of the cost.

### RAM

| Board | Program buffer | Fast code array (proposed) | Frame | Net change in static RAM |
| --- | ---: | ---: | ---: | --- |
| ESP32, Pico | 8,192 bytes | 2,048 words = 8,192 bytes | 256 bytes (today 320) | about +8.2 KB, plus the 1 KB target bitmap during upload |
| Uno R4 WiFi | 4,096 bytes | 1,024 words = 4,096 bytes | 128 bytes (today 192) | about +4.0 KB, plus 512 bytes during upload |
| Arduino Uno | 1,024 bytes | none | unchanged | none |

The array is sized for one word per four program bytes. The two bench
programs need one word per 3.2 and 3.3 bytes of code; the worst case is one word per
byte. A program whose fast form does not fit runs in the stack interpreter.
The right size is an open question below.

## Verification

1. **Differential, generated.** A generator of valid programs (the validator's
   own grammar, biased towards loops, locals and calls) and a fuzzer over raw
   bytes; every input that validates runs in both interpreters against the
   same recording HAL, at several budgets including ones that stop mid-loop,
   and must agree on status, return value, `instructions_executed`, fault
   offset, final stack (tags and values), open handles and the effect trace.
2. **Proof soundness, negative controls.** For each rule of the type pass, a
   program that breaks only that rule must be left to the stack interpreter;
   a deliberately weakened pass must be caught by the differential test.
3. **Containment.** A fast code array filled with random words must not
   panic, must not touch memory outside the frame, and must not reach a pin
   whose handle is not open (run under Miri on the host and with the
   recording HAL).
4. **Staleness.** After any write to the program buffer the fast form is
   gone; a test writes one byte and checks the next run is in the stack
   interpreter.
5. **Bench.** BVM20 unchanged, all three boards, before and after, with the
   fast form on and off in the same image.

## Open questions

1. **Fast code array size.** One word per four bytes holds the bench programs
   with room, but the ratio for real SDK output is unknown. Measure a corpus
   of compiled Python and TypeScript programs before fixing it. An
   alternative is to let the fast form replace the bytecode in RAM after
   translation (the host holds the bytes), which costs no RAM but ends
   read-back and replay from the board's own copy.
2. **Types that merge.** How often does real SDK output give a position
   `u8` on one path and `u32` on another? If often, the type pass should
   widen integers at a merge (keeping the tag only for the value a run
   returns) instead of giving up.
3. **Byte buffers.** Left to the stack interpreter here. Programs that talk
   to a bus use them, usually outside their tightest loop; whether to give
   the fast form a typed reference to the side table should follow a
   measurement of such programs (BVM24's workloads).
4. **The Pico.** Its fast operation costs 29 instructions where the others
   cost 13 to 17. Restructuring the loop for the M0+ (fewer live values
   across the dispatch) is unmeasured.
5. **Replay cost.** Recovering the fault offset and the tagged stack by
   replaying the translator is linear in program size on a path that ends a
   run. For an 8 KB program on the Pico that is a few milliseconds; if a
   paused background run needs its tagged stack more often than that, a
   small table of check points is the alternative.
6. **The ESP32's cycles per instruction.** Board VM's code runs at about 1.8
   cycles per instruction there, from RAM. Which instructions take the extra
   cycles (taken branches, load-use delays, the jump table's literal loads)
   has not been separated; it bounds what any loop shape can reach.
7. **`pulse`.** Its gap is dominated by the return from a sleep, not by the
   interpreter. The fast form should not change it; the bench will say.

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
* **Prototype.** On `claude/board-vm-fast-proto`: `BVM_BENCH_FASTPROTO=fused`
  (or `plain`, the *folded* translation) in the environment of
  `build.sh <board> embedded <workload> <out>`, then `flash.sh` and
  `bvm-bench collect <board> <port> embedded <workload> 5 <file>`.
