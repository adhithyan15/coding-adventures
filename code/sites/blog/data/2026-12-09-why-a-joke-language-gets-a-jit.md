---
title: Why a joke language gets a JIT compiler
date: 2026-12-09
excerpt: Brainfuck has eight instructions and no reputation to protect, which makes it the cheapest place to learn why register VMs and JIT compilers are hard. Here is what the repository actually runs, what it does not, and why we build the platform one small language at a time.
---

# Why a joke language gets a JIT compiler

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

The repository's Language Platform track (the site's product page files it under "Languages & Compilers") has a JIT compiler. One of the first languages it was proven on is Brainfuck, a language whose entire specification fits in a tweet. The owner finds that funny, and so do we. This post uses the joke to explain a real thing: why register virtual machines and JIT compilers are hard, and why the cheapest way to get one right is to try it on something tiny first.

Everything below was checked against `origin/main` at `1115984aeb` unless stated. Where a claim is about what is not there, we say so.

## The joke, and the part that is not a joke

Brainfuck has eight instructions: `> < + - . , [ ]`. A tape of byte cells, one pointer, loops. The repository carries a plain `brainfuck` package in 11 language lanes (C#, Elixir, F#, Go, Haskell, Lua, Perl, Python, Ruby, Rust, TypeScript; count from `ls code/packages/*/brainfuck`), plus compilers that take it to IR, WebAssembly, the JVM, the CLR and RISC-V in various lanes.

The joke is that this is a lot of machinery for a language designed to be annoying. The serious part is that the annoyance is the point. Brainfuck has no functions, no types beyond a byte, no strings, no scopes. Every difficulty you then hit is a difficulty of the execution machinery, not of the language. When something goes wrong in a JIT for Brainfuck, you cannot blame the frontend.

## Why a register VM is harder than a stack VM

A stack VM has one rule: operands are on top of the stack. `a + b` is "push a, push b, add". Nothing needs a name, and the compiler never decides where a value lives.

A register VM names its operands. `add v, v, k` means "add register `k` to register `v`, put the result in `v`". That is faster, because there is no push and pop traffic, and it maps closely to real CPUs. It is harder because someone now has to decide:

- **Which values get which registers**, and what happens when there are more live values than registers (register allocation, spilling).
- **How operands are encoded.** Our generic JIT's bytecode uses 1-byte register indices, so 256 registers, 8-byte little-endian `i64` constants, and 16-bit relative branch offsets (header comment of `code/packages/rust/jit-core/src/generic_jit.rs`). Every one of those widths is a limit someone has to remember.
- **What a name means across a branch.** The Brainfuck compiler's own header explains a trap here. The IIR looks SSA-shaped, one destination per instruction, but the VM's frames are plain mutable slots, and there are no phi-nodes. If a frontend renamed values SSA-style, a name assigned only inside a skipped loop body would be undefined afterwards. So the Brainfuck frontend gives up on fresh names and uses four fixed registers: `ptr`, `v`, `c`, `k` (`code/packages/python/brainfuck-iir-compiler/src/brainfuck_iir_compiler/compiler.py`).

Here is what that costs. This is real output from the compiler for the program `+>-`, with the run command below:

```text
const ptr [0] u32
load_mem v ['ptr'] u8
const k [1] u8
add v ['v', 'k'] u8
store_mem None ['ptr', 'v'] u8
const k [1] u32
add ptr ['ptr', 'k'] u32
load_mem v ['ptr'] u8
const k [1] u8
sub v ['v', 'k'] u8
store_mem None ['ptr', 'v'] u8
ret_void None [] void
```

Each `+` or `-` is four instructions (load the cell, load the constant 1, add or subtract, store). Each `>` or `<` is two. Compiling `+++` gives 14 instructions in total: one to start the pointer, twelve for the three increments, one to return. Compiling `[-]` gives 11. We counted these by running the compiler, not by reading it.

Notice what is not here. Nothing folds `+++` into "add 3", and nothing turns `[-]` into "set the cell to zero". Those are the classic Brainfuck optimisations and they make good teaching examples, but the IIR frontend does not do them. The static AOT path has a generic peephole pass that merges consecutive `ADD_IMM` instructions (`code/packages/python/ir-optimizer/src/ir_optimizer/optimizer.py`). The spec for the AOT compiler (BF03) also lists `clear_loop`, `copy_loop` and `scan_loop` passes, and BF07 names bracket optimisation as a non-goal. We found no `clear_loop` pass in the tree, so we treat it as planned, not done.

## What a JIT has to get right

A JIT takes code that is already running in an interpreter and replaces it with something faster, while the program is live. Each word in that sentence is a place to be wrong.

1. **Emit code that does the same thing.** Not "roughly", the same thing, including byte wraparound (200 plus 100 is 44, not 300) and what happens at the edge of the tape.
2. **Put the code somewhere executable.** Modern operating systems enforce W^X, write xor execute: a page is writable or executable, not both. `code/packages/c/os-platform/include/os_platform/jit.h` documents the protocol this forces: allocate read-write, write the bytes, then flip to read-execute and flush the instruction cache. On Apple Silicon the page toggles per thread, and on arm64 forgetting the cache flush runs stale bytes.
3. **Agree on a calling convention.** Compiled code and the interpreter must agree on where arguments live and how a value comes back.
4. **Know when to give up.** If assumptions made at compile time stop holding, the JIT must fall back to the interpreter. In `jit-core` the rule is that a compiled function whose guards fail more than 10 percent of the time is invalidated for good (`code/packages/rust/jit-core/README.md`).
5. **Never differ from the interpreter.** The interpreter is slow but simple, so it is the oracle. A JIT that is faster and wrong is worse than no JIT.

### What our Brainfuck JIT is, and is not

This is where we do not want to overclaim. There are two JITs that run Brainfuck here, and neither emits x86 or ARM machine code for it.

- **The Python wrapper compiles to WebAssembly.** `BrainfuckVM(jit=True)` attaches `jit-core` with the in-house WASM backend, lowers the IIR to WASM bytes, and runs them on the repository's own `wasm-runtime` (BF05 and BF06 specs, `vm.py`). The compiler's own comments say why the loop shape matters: `ir-to-wasm-compiler` only recognises a structured loop with a forward conditional branch and a back-jump, so the frontend emits exactly that. Brainfuck's brackets become `loop_N_start` and `loop_N_end` labels, with the matching jumps filled in by construction.
- **The Rust generic JIT compiles to its own bytecode.** `GenericCirJit` handles the standard typed opcodes, a builtin registry (`putchar`, `getchar`) and, for the tape, an optional linear memory. That is a compact bytecode with a dispatch loop, not native code.

The machine-code story exists elsewhere in the repository. `os-platform` has the W^X allocator in C, and `LANG-FULL-IMPLEMENTATION.md` records generated ARM64 code being installed through `jit-loader-macos` and called, with `200u8+100u8=44`. We did not find Brainfuck going through that path, so we do not say it does.

### The oracle in practice

The Python package tests the JIT against the interpreter directly. `test_jit.py` runs the same program with `jit=False` and `jit=True` and asserts identical bytes for both I/O-free programs and I/O programs. A flag, `is_jit_compiled`, says whether the JIT actually ran, which matters because the fallback is silent: if anything in the compile or run path fails, `_try_jit_run` returns false and the interpreter takes over. Without the flag, a JIT test can pass while testing the interpreter.

Here is a real run, on Hello World, with the interpreter and the JIT:

```text
b'Hello World!\n' False
b'Hello World!\n' True
```

Same bytes, and the second line's `True` says the WASM path ran. The generic JIT's history has a better example of why the oracle matters. In Phase I of `LANG-PLATFORM-MATRIX.md`, running every language through the JIT surfaced a bug that had nothing to do with Brainfuck: `GenericCirJit::run` ignored its arguments, so Nib's `double(x)` read its parameter from a zeroed register and returned 0. It was fixed in `jit-core` 0.4.0 by binding parameters to registers `0..n`. A separate entry in the Rust `jit-core` changelog (the #18470 re-review) records a boolean reaching a builtin as an integer on the compiled tier, so a function answered `#f` interpreted and `#t` compiled. Both were found because two engines disagreed on one program.

## Why we do this on a tiny language first

Our platform claim is that one narrow IR (IIR) can be lowered to many targets with the same observable behaviour. The Language Platform product page names them: native code, LLVM, WASM, the JVM, the CLR, a VM and a JIT, with BEAM on selected rows. Proving that on a large language is slow, because every failure might be the language's fault.

So we build the platform one small language at a time, and each language is a cheap proof of one layer:

| Language | What it is cheap proof of |
|---|---|
| Brainfuck | a register VM, a byte tape, byte I/O, loops |
| Nib | narrow integer types and masking, functions with parameters |
| Twig | closures, lists, boxed values |
| Dartmouth BASIC, ALGOL 60 | classic procedural languages with I/O |

Brainfuck's slot is the first rung. The Language Platform matrix (`code/specs/LANG-PLATFORM-MATRIX.md`) records the order the columns were closed. The VM column was green for five languages and then needed one generic fix for Brainfuck: `vm-core` 0.4.0 added `alloc_bytes`, `load_byte` and `store_byte` so a cell is `memory[base + idx]`, and a store masks to a byte. There is no Brainfuck-specific code in the VM. The same matrix then did the same for LLVM, WASM, the JVM and the CLR, each time with Brainfuck as the "last cell", and the JIT column last of all.

The result is that Brainfuck is a row in the shared test table, `code/packages/rust/lang-aot/tests/lang_matrix.rs`. That file has nine entries with `lang: Language::Brainfuck`. Six are the main rows, and each declares eight backends: native AOT, LLVM, WASM, JVM, CLR, VM, JIT and BEAM. They include the nested-loop multiply `[>[->+>+<<]>>[-<<+>>]<<<-]`, which prints `HA`, and `,[.,]`, which echoes its input. The other three are narrow single-backend cases. `LANG-PLATFORM-MATRIX.md` states the rule that makes the table worth anything: each row declares only the backends it has been run on, and a cell counts only when it runs.

Where the project history is visible in the repository, the ladder is dated: PR #3673 (merged 2026-05-20) added the multi-language AOT driver for Twig, Nib and Brainfuck, and PR #5403 (2026-06-11) put the cross-backend goal on every frontend. We did not find the PR numbers for BF04 to BF06 in the shallow history available to us, so we cite their specs instead.

## What to take from it

The humour is real but not decorative. Brainfuck is useful because it is hard to hide behind. A register VM with four registers and eight source characters still forces you to choose an operand encoding, a loop shape the next stage recognises, a story for the tape, and a way to prove the fast path equals the slow one. A language that large would bury each of those under its own feature list.

## How to check any of this yourself

```sh
cd code/packages/python/brainfuck-iir-compiler
PYTHONPATH="src:../test-bootstrap/src:..." python3 tests/run_tests.py
```

The `BUILD` file lists the full `PYTHONPATH`. On our run it printed TAP `1..74` and every test was `ok`, including `test_hello_world_jits_via_wasi` and the two interpreter-versus-JIT parity tests. The lane's source files are the ones named above.

## What we did not verify

- We did not run `lang_matrix` (a full Rust build did not fit on the machine we used), so the row and backend counts come from reading the source, not from a run.
- We did not run Brainfuck through any native-code JIT, and found no evidence that one exists.
- Speed. We have no benchmark showing the Brainfuck JIT is faster than the interpreter, so we make no performance claim.
