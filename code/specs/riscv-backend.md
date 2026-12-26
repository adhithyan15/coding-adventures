# `riscv-backend` spec

> **Status:** v0.1.0 — Phase 7 (FINAL lane) of the historical-arch
> backend migration, 2026-06-03.

## Purpose

RV32I implementation of the `jit_core::backend::Backend` trait.
Mirror of `aarch64-backend` / `x86_64-backend` / `ge225-backend` /
`intel4004-backend` / `armv7-backend` / `intel8008-backend`.

Lowers `Vec<CIRInstr>` (typed, monomorphised) to a little-endian
`Vec<u8>` of RV32I machine code via `riscv-encoder`.

## Why this crate exists (Phase 7 of the historical-arch backend migration)

RV32I was the **original** historical-arch lane (the A1+ cascade
from May 2026).  It shipped at the wrong layer — `iir-to-riscv`
consumed dynamic IIR (`add a b` with unknown operand types) and
emitted bytes directly.  That bypassed `aot_core::infer` and the
shared `Backend` trait — every other arch backend would have to
redo type inference and re-implement the registry hookup.

Phase 7 corrects that.  `riscv-backend` consumes CIR (typed:
`add_i64`, `cmp_lt_u32`) and plugs into the same registry as
`aarch64-backend` / `x86_64-backend`.  The architectural
correctness win — every arch backend uses the same
`aot_core::infer` + `aot_core::specialise` + `Backend::compile`
pipeline — is delivered as Phase 7 lands, closing the historical
migration.

## Current scope - executable scalar core

The initial migration shipped a minimal emitter. The current increment keeps
the same CIR contract while adding an executable scalar RV32I core:

| CIR op family | Lowering |
|---------------|----------|
| `const_*` (RV32-width literal) | `addi` or `lui` + `addi` |
| Scalar integer ops | `add`, `sub`, `and`, `or`, `xor`, shifts, `neg`, and `not` |
| Scalar comparisons | Signed or unsigned RV32I comparison sequences |
| `ret_*` | `addi a0, src_reg, 0` + `jalr x0, x1, 0` |
| `ret_void` | `addi a0, x0, 0` + `jalr x0, x1, 0` |
| Empty CIR body | `jalr x0, x1, 0` |

The backend accepts up to eight integer parameters through the standard
`a0` through `a7` starter ABI. Unsupported CIR operations and types return a
`BackendError` from the inherent `compile()` method, or `None` from the
`Backend::compile` trait method. AOT treats `None` as a per-function compile
failure; JIT keeps execution on the interpreter tier.

## Wire format

Each instruction is a 32-bit RV32I word, flattened to little-endian bytes per
the RISC-V spec. Per-function byte streams can be concatenated directly;
`lang-aot` writes them straight to disk as a flat `.bin`.

## Value placement

CIR is not SSA: a variable may be assigned on both arms of a branch, and a
loop reassigns its counter on every turn.  The lowering reads instructions in
text order, so it keeps **no value in a register between instructions**.
Every parameter and destination owns an 8-byte slot in the function's frame;
each instruction loads its operands, computes into different registers and
stores its result, sign- or zero-extended to 64 bits.  Calls load their
arguments from the slots into `a0` through `a7`, so nothing is saved around
them.  A frame may be at most 32 KiB (`FrameTooLarge`); offsets past the
12-bit immediate form the address in `x31`.  A conditional jump is a
two-word "branch over a `jal`", so it reaches 1 MiB.

An earlier register allocator tracked locations in text order.  It gave wrong
results and endless loops at joins (#23340); the backlog items below that
describe spilling are history.

A narrow unsigned shift (`u4`, `u8`, `u16`) by 32 or more gives 0 (NIB00 N4);
RV32 alone would use the count modulo 32.  `ret_void` leaves 0 in `a0`.

In a linked module every function with a frame checks, on entry, that the
frame does not reach below the end of the image, or below the heap cursor when
the module has a heap; a dynamic `alloc_bytes` likewise may not reach `sp`.
Either failure is the memory-bounds exit, status `2`, instead of overwritten
code or data.

## Pinned byte sequences

| Program | CIR | Emitted bytes |
|---------|-----|---------------|
| Twig `42` (`compile`) | `const_i64 v=42; ret_i64 v` | a one-slot frame; the eleven words are pinned in `riscv-backend`'s tests |
| `ret_void` only | `ret_void` | `addi a0, x0, 0` then `[0x67, 0x80, 0x00, 0x00]` |
| Empty CIR | (none) | `[0x67, 0x80, 0x00, 0x00]` |
| BASIC `PRINT 1.5` | f64 bit-pair `const; call_builtin print_f64; ...` | host byte output `1.5\\n` |

## Backend trait surface

| Trait method | Behaviour |
|--------------|-----------|
| `name()` | returns `"riscv32"` |
| `compile(ir)` | returns `Some(bytes)` for supported CIR ops; `None` otherwise |
| `compile_function(ctx, ir)` | Uses `FunctionContext` parameters to map integer arguments to `a0` through `a7` |
| `run(binary, args)` | Loads the flat binary into `riscv-simulator`, passes up to eight integer arguments in `a0` through `a7`, and returns the final `a0` value |

## Error variants

| `BackendError` variant | Trigger |
|------------------------|---------|
| `UnsupportedOp(String)` | CIR operation outside the scalar core |
| `UnsupportedType(String)` | Type needing a representation beyond one RV32 register |
| `UnsupportedFloat { site, ty }` | An unsupported floating-point form reached the backend, such as `f32`. Raw f64 constants, moves, parameters, calls, and returns use an opaque low/high integer pair, and add/sub/mul/div, comparisons, and signed i64 conversions use simulator host services. RV32I has no floating-point register bank; floats otherwise need the `F`/`D` extensions (RV32F/RV32D). `site` names the CIR op or parameter that carried it. |
| `InvalidOperand(String)` | Malformed CIR operands or destinations |
| `UndefinedVariable(String)` | A variable is read before any instruction defines it |
| `ImmediateOutOfRange(i64)` | A compatibility `i64` literal cannot fit in RV32 |
| `OutOfRegisters` | One instruction has more operands than there are register pairs |
| `FrameTooLarge(usize)` | A function's variables need more than 32 KiB of stack |
| `TooManyArguments(usize)` | More than eight starter-ABI parameters or arguments |
| `CallOutOfRange` | A linked direct-call target is beyond the `jal` range |
| `ExecutionDidNotHalt` | Simulator step limit was exceeded |

## Tests

Focused tests pin the Twig `42` word sequence, execute its actual `lang-aot`
output through the simulator, and cover arithmetic, comparisons, 32-bit
literals, narrow integer masking, starter-ABI parameters, values across branches
and loops, the stack guard,
unsupported wide arithmetic, unsupported calls, and bounded simulator execution.

## Executable scalar core

The first post-migration increment expands the minimal emitter into an
executable scalar RV32I core. It supports 32-bit integer and boolean
constants, arithmetic, bitwise operations, shifts, comparisons, up to eight
ABI arguments, and return values. `run_binary` and `Backend::run` execute the
generated bytes in `riscv-simulator`; the simulator now reports whether the
program halted and how many instructions it executed.

Wider constants and `add` / `sub` / `mul` now use low/high register pairs;
the simulator runner exposes the pair through `a0` and `a1`. Other wide
operations remain intentionally rejected until their pair-aware sequences are
implemented.

## Simulator host ABI

Programs running under the in-tree simulator can request host services with
`ecall` while `mtvec` is zero. `a7` selects the service and arguments use the
standard `a0` / `a1` registers:

| Service | `a7` | Arguments | Effect |
|---------|------|-----------|--------|
| Exit | `1` | `a0`: signed status | Halts the guest and records `Exit(status)` |
| Write signed integer | `2` | `a1:a0`: signed `i64` | Records `WriteI64(value)` and continues |
| Write byte | `3` | `a0`: low byte | Records `WriteByte(value)` and continues |
| Read byte | `4` | none | Returns the next input byte in `a1:a0`, or signed `-1` at EOF |
| f64 add/sub/mul/div | `5`-`8` | lhs bits: `a1:a0`; rhs bits: `a3:a2` | Returns IEEE-754 f64 result bits in `a1:a0` |
| f64 comparison | `9` | lhs bits: `a1:a0`; rhs bits: `a3:a2` | Returns signed `-1`, `0`, or `1` in `a1:a0` |
| i64 to f64 | `10` | signed i64: `a1:a0` | Returns IEEE-754 f64 bits in `a1:a0` |
| f64 to i64 truncation | `11` | f64 bits: `a1:a0` | Returns truncated signed i64 in `a1:a0`; halts with exit status `3` for NaN, infinity, or an out-of-range result |
| f64 floor | `12` | f64 bits: `a1:a0` | Returns IEEE-754 f64 floor bits in `a1:a0` |
| f64 byte output | `13` | f64 bits: `a1:a0` | Appends the host's decimal rendering as UTF-8 bytes |

Installing an M-mode trap vector leaves architectural `ecall` trap behavior
unchanged. `riscv_backend::run_binary` exposes `WriteI64` values through
`RunResult::output` and clears `a7` before its private return trampoline, so
a program's last host service cannot be replayed as the terminal halt.

`call_builtin "print_i64", value` lowers to the write service. This gives Nib
programs a source-to-RV32I-to-simulator printing path without requiring an
external runtime image.

`call_builtin "putchar", value` and `call_builtin "getchar"` lower to the
byte services. `run_binary_with_input` supplies deterministic input bytes and
`RunResult::byte_output` exposes produced bytes for source-level tests.

The f64 services are a simulator-host soft-float ABI for RV32I binaries, not
the RISC-V F/D instruction-set extensions. They use raw IEEE-754 bits split
low/high across consecutive integer argument registers so a later backend
lowering can execute floating-point IIR on the in-tree simulator while keeping
the emitted instruction stream RV32I.

## Module images: the entry stub

A module image is flat: the CPU starts at byte 0 with every register zero, so
`ra` holds no return address. An entry function placed at byte 0 would `ret`
to itself and restart for ever. `compile_module` therefore begins every image
with a six-word stub, and the entry function follows at byte `0x18`
(`ENTRY_STUB_BYTES`):

```text
0x00  bne  sp, x0, +8     keep a stack the loader already set up
0x04  lui  sp, 0x10       otherwise sp = 64 KiB
0x08  jal  ra, main
0x0c  addi a7, x0, 0      main returns here
0x10  ecall               halt
0x14  jal  x0, 0          spin if the ecall ever returns
```

The halt is `riscv-simulator`'s: `ecall` with `mtvec = 0` and an `a7` that
names no service. **The image halts only in `riscv-simulator`.** On bare
metal with `mtvec = 0` the `ecall` traps to address 0, which is the stub, and
since `sp` is now non-zero it calls `main` again. Where the `ecall` returns
instead, as under Linux user-mode syscall rules (`qemu-riscv32`), the
self-loop spins rather than running into `main`. The stub
assumes RAM reaches 64 KiB unless the loader set `sp`. Every function,
including the entry, still ends in a real `ret`, so a recursive entry works.
A module with no functions is the three halt words. `compile` (one function, no
module) has no stub and still needs a caller.

## Module globals

`compile_module` collects `global_load` and `global_store` names in stable
first-seen order across the linked CIR module. Each name owns an aligned,
zero-initialized eight-byte slot appended after the text image. Scalar globals
use the low word; `i64` and `u64` globals use both words. The global name and
its CIR type must agree at every access. Lowered code materializes the final
slot address after module layout, so calls share one storage location while
the selected entry function can seed language-level static initializers.

## Prioritized backlog

1. [x] **Control flow:** label binding and branch backpatching for CIR conditional
   jumps, followed by boolean source-language conditional end-to-end tests.
2. [x] **Wide value core:** register-pair lowering for full-width `i64`/`u64`
   constants, addition, subtraction, returns, and a Nib arithmetic fixture.
3. [x] **Wide comparisons:** pair-aware signed and unsigned comparisons plus a
   numeric Nib conditional source-to-simulator fixture.
4. [x] **Wide bitwise operations:** pair-aware `and`, `or`, `xor`, and `not`,
   plus a Nib bitwise source-to-simulator fixture.
5. [x] **Wide shifts:** pair-aware logical and arithmetic shifts for an RV32I
   shift count, including counts crossing the 32-bit word boundary.
6. [x] **Nib shift frontend:** `<<` / `>>` syntax lowers to typed IIR shifts,
   with a Nib source-to-RV32I-simulator fixture covering both operations.
7. [x] **Wide multiplication:** RV32M `mul` / `mulhu` lowering for full-width
   signed and unsigned values, including a Nib source-to-simulator fixture.
8. [x] **Chained wide shifts:** reuse a dead left-hand register pair for a
   following wide right shift, with direct CIR and Nib source-to-simulator
   fixtures for `(1 << 6) >> 1`. General spilling remains the allocator item.
9. [x] **RV32M divide/modulo substrate:** encoder and simulator support for
   `div` / `divu` / `rem` / `remu`, including defined zero-divisor behavior.
10. [x] **Wide unsigned division and modulo:** pair-aware restoring division for
   `u64`, including RV32M-compatible zero-divisor results.
11. [x] **Wide signed division and modulo:** normalize signs around the unsigned
   pair loop, including `i64::MIN / -1` behavior.
12. [x] **Nib division frontend:** Nib `/` already lowers to typed `div`; add a
   source-to-RISC-V-simulator fixture to keep that end-to-end path covered.
13. [x] **Nib modulo frontend:** `%` lowers to typed `mod`, with a
   source-to-RISC-V-simulator fixture.
14. [x] **Scalar register allocation:** spill live RV32 values to stack slots and
   emit a frame, removing the six-temporary limit for scalar CIR.
15. [x] **Wide register allocation:** spill live 64-bit register pairs and add
   pair-aware reloads, extending the scalar frame allocator to wide CIR values.
   Pair arithmetic, bitwise operations, shifts, division, and comparisons reload
   live spills. Allocation tracks the three physical pair slots, evicts scalar
   occupants when necessary, and preserves live aliases when a pair spills.
16. [x] **Complete wide spill coverage:** mixed scalar/pair allocation uses
   coherent pair slots, reclaims dead values of either width, and spills live
   scalar or wide values as needed under arbitrary temporary pressure.
17. [x] **Calls and modules:** module-local calls link as PC-relative `jal`,
   preserve `ra`, marshal scalar or `i64`/`u64` pair arguments through `a0`
   through `a7`, and save register-resident scalar or pair values live across a
   call. Nib argument and live-value calls execute from the selected entry
   function in the simulator.
18. [x] **Host runtime ABI:** simulator `ecall` services expose exit and signed
   64-bit integer output; `print_i64` lowers through that ABI and Nib output is
   captured by the source-to-simulator fixture.
19. [x] **Module globals:** collect typed `global_load` / `global_store` names
   across a linked module, append zero-initialized 64-bit slots after code, and
   lower scalar and pair accesses. Nib `static` values survive linked calls in
   the source-to-simulator fixture.
20. [x] **Static byte buffers:** lower compile-time `alloc_bytes` requests plus
    zero-extending `load_byte` and truncating `store_byte` operations into an
    appended, zero-filled module-data region for tape-like payloads. Brainfuck
    mutation now compiles through `lang-aot` and executes in the simulator.
21. [x] **Dynamic byte allocation and bounds:** module-local non-constant
    `alloc_bytes` requests use a zero-filled bump heap under the in-tree
    simulator. Byte accesses retain their allocation length and halt through
    host exit status `2` when the offset is out of range.
22. [x] **Wide reassignment:** allow a word-sized `i64`/`u64` value to widen or
    spill when an in-place wide operation reuses its destination; Brainfuck
    pointer motion now reaches the byte bounds guard from source.
23. [x] **Escaped byte-buffer ABI:** byte buffers use the low/high words of
    their existing `i64`/`u64` representation for address/length, so checked
    access survives moves, calls, returns, and globals without a separate ABI.
24. [x] **Data images:** append deduplicated initialized UTF-8 byte images to
    the module alongside code. `str_const` produces their address/length pair,
    giving string and array runtimes addressable initialized program data.
25. [x] **Host character I/O:** byte-oriented input/output services back
    `getchar` / `putchar`; Brainfuck `.` now emits observable simulator output.
26. [x] **BASIC integral literal output:** initial target-only lowering made a
   finite whole-number `PRINT` literal executable before the f64 ABI existed.
27. [x] **Call argument ABI:** marshal scalar and pair-value arguments into
   `a0` through `a7`, including word-sized wide values, and preserve the narrow
   CIR view of ABI-normalized wide parameters.
28. [x] **Typed CIR moves:** lower scalar and wide `mov_*` copies, including
   copies with a live wide source. Nib `let` bindings can now flow into direct
   calls and execute in the simulator.
29. [x] **Incoming parameter call preservation:** save values live across a
   direct call before argument marshalling overwrites incoming `a0` through
   `a7` ABI registers. Recursive integer formatting keeps its caller state.
30. [x] **BASIC integral expressions:** make BASIC variables, `+`/`-`/`*`
   arithmetic, control flow, and `LET` executable from source through RV32I.
31. [x] **Simulator soft-float host ABI:** IEEE-754 f64 bit pairs use a
   deterministic `ecall` service family for arithmetic, comparison, and i64
   conversions; this is the substrate for executable RV32I soft-float code.
32. [x] **f64 bit-pair ABI foundation:** represent f64 CIR values as opaque
   low/high 32-bit pairs for constants, moves, parameters, direct calls, and
   returns. This deliberately excludes globals and arithmetic lowering.
33. [x] **RISC-V soft-float operation lowering:** lower f64 add/sub/mul/div,
   comparisons, and finite in-range signed i64 truncating conversions through
   the simulator host ABI while preserving live caller values across each host
   call.
34. [x] **Soft-float floor and conversion-fault ABI:** add an IEEE-754 f64
   floor service plus fail-closed NaN/infinity/out-of-range signaling for
   real-to-integer conversion. This must replace the host language's
   saturating cast and lower `real_to_int_floor` without substituting
   truncation for negative values.
35. [x] **BASIC fractional REAL execution:** run Dartmouth BASIC fractional
   arithmetic through the RISC-V soft-float lowering and render the final f64
   through a host byte-output ABI, with a source-to-simulator
   `LET A = 1.25; PRINT A + .5` fixture. This was the initial compatibility
   milestone; the guest formatter supersedes it for BASIC `PRINT`.
36. [x] **Guest-side BASIC REAL formatter:** execute the existing normal and
   scientific BASIC REAL formatter helpers in RV32I guest code, including a
   source-to-simulator `1.75` / `1.23457E-04` byte-output fixture.
37. [x] **Loop-aware value lifetimes:** give f64 values and pair values in
   backward-branch functions stable frame homes, retaining them across dynamic
   loop iterations and control-flow joins. The BASIC formatter's mutable trim
   and digit-count loops are covered by the REAL source-to-simulator fixture.
38. [x] **BASIC REAL division:** lower `/` through the f64 soft-float ABI and
   execute a fractional `3 / 2` BASIC source-to-simulator fixture, preserving
   Dartmouth BASIC's REAL division semantics.

Each item should land as a focused PR with an end-to-end fixture from the
highest-level language it enables. New constraints discovered while carrying
an item out belong in this list before the next item is selected.
