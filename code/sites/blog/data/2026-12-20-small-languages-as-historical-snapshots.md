---
title: Small languages as historical snapshots
date: 2026-12-12
excerpt: Nib is shaped by a 4-bit chip from 1971 and Oct by an 8-bit chip from 1972. Beside them sit implementations of ALGOL 60, COBOL-60, Dartmouth BASIC and early Lisp. Why we grow programming languages one hardware generation at a time, and what each one teaches.
---

# Small languages as historical snapshots

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

Our CPUs climb the historical ladder one chip at a time. Our languages do the same. Instead of starting with a large language and cutting it down to fit small hardware, we design small languages that fit a particular machine exactly, and add one idea at a time as the hardware grows. Each one is a snapshot of what programming that machine could reasonably be. Facts below were checked against `origin/main` at `9a64a98004`.

## Nib: what a 4-bit machine allows

Nib (`code/specs/NIB00-nib-language.md`) was designed to compile to the 4004 instruction set, the first commercial microprocessor, released in 1971. The name is a pun on the nibble, its 4-bit word. The spec explains each language feature by pointing at the hardware:

- **Types:** `u4`, `u8`, `bcd` and `bool`, and nothing else. A `bcd` addition emits the decimal-adjust instruction for you.
- **Overflow is spelled out.** `+%` wraps and `+?` saturates, so the programmer chooses what a 4-bit overflow means instead of meeting it by surprise.
- **Hardware limits are compile errors.** The chip has a 3-level hardware call stack and no stack in RAM, so Nib limits call depth, forbids recursion, has no heap, limits static RAM to 160 bytes and requires loop bounds to be constants.
- **What is missing is missing for a reason.** There is no multiply or divide (the chip has neither), no pointers, arrays, strings, signed integers or floating point. The spec has a table giving the hardware reason for each.

Here is a whole Nib program from the Ingot-4 golden corpus (`code/specs/data/ingot4/golden/G6.nib`), multiplication by repeated addition, because there is no multiply instruction:

```text
fn mul(a: u4) -> u4 { let r: u4 = 0; for i: u4 in 0..4 { r = r +% a; } return r; }
fn main() { let p: u4 = mul(3); }
```

Nib is no longer only a curiosity. It is the language that chose Ingot-4's instruction set: the chip implements exactly the 21 opcodes the Nib compiler emits. Building the chip also found four miscompilations in that compiler, from a carry flag that leaked between additions to loops that never ended. They were fixed in the compiler before any hardware was built. A small language with a small, exact target is easy to check end to end, and that is the point.

Nib also has the tooling a modern language has. The Rust lane alone carries a lexer, parser, type checker, formatter, language server bridge, debug adapter and semantic-token highlighter, and Nib runs through the shared execution matrix described in our earlier post "Eight backends, one answer".

## Oct: what an 8-bit machine adds

Oct (`code/specs/OCT00-oct-language.md`) is Nib's sibling for the 8008, released in 1972. It keeps Nib's discipline and adds what the new chip made possible:

- **An 8-bit native type**, `u8`, which wraps modulo 256.
- **Port I/O as expressions.** `in(port)` and `out(port, value)` reflect the 8008's separate I/O space of 8 input and 24 output ports, and port numbers are range-checked at compile time.
- **Carry arithmetic.** `adc()` and `sbb()` expose the carry flag, which is how 16- and 32-bit arithmetic is done on an 8-bit machine.
- **Rotations.** The four accumulator rotate instructions are first-class.
- **Register discipline.** Only four registers (B, C, D, E) hold locals, so a function has at most four locals and four parameters, and call depth is limited to 7 because the 8008's internal stack has 8 levels and one holds the program counter.

The spec's third design principle is "a path to 8080". Oct v2 is planned to add a `u16` type backed by register pairs and stack-based locals, because the 8080 has a real stack in memory where the 8008 had an internal one. The spec is careful about one thing: an 8008 image is not an 8080 image. The two chips assign different bytes to the same operations (an unconditional jump starts with `0x7C` on one and `0xC3` on the other), so source compatibility has to be earned with a separate code generator and tests.

Oct is the language the second chip in the family, Ingot-8, is planned to run. Its full compile chain to 8008 machine code was built in the Python lane, which is now frozen. In Rust, Oct compiles to the shared IR, and the IR-based 8008 backend covers only constants and returns so far. Moving Oct onto that route is the first job on the way to Ingot-8.

## MacroNib and MacroOct: a preprocessor proving ground

Real languages grow a preprocessor, and C's is famously hard to get right. Rather than start with C, the repository's generic preprocessor engine (`code/specs/PREP01-generic-source-preprocessor.md`) was built against two new dialects of these small languages, each with its own deliberately non-C directive syntax:

- **MacroNib**, assembler-flavoured: `.include`, `.set`, `.ifdef`, `.else`, `.endif`.
- **MacroOct**, with `@`-prefixed directives.

Nib and Oct themselves are never modified. Each dialect's preprocessor runs first, and the unchanged Nib or Oct parser takes over. That gives a clean test: a MacroOct program must compile to the same IR as its hand-expanded Oct equivalent. Two different directive syntaxes keep the engine from quietly becoming C-shaped. The hard shared parts (the source map, include cycles, non-recursive macro expansion and resource bounds against expansion bombs) are written once.

## The historical languages

Beside the languages we invented sit implementations of languages that really existed, each written from its period definition. The shared IR's language list (`code/packages/rust/lang-aot/src/lib.rs`) includes FLOW-MATIC, COBOL-60, ALGOL 60, Dartmouth BASIC and McCarthy's Lisp, alongside modern ones such as Python, Ruby and JavaScript. Some of these have their own period hardware too: `dartmouth-basic-ge225-compiler` compiles BASIC for a simulated GE-225, recreating the 1964 Dartmouth time-sharing experience, and an earlier post ran a 1960s game on a simulated PDP-8.

The repository's frontend contract (`code/specs/LANG84-grammar-driven-versioned-frontends.md`) makes the snapshot idea explicit. Every language is defined by a tokens file and a grammar file, and "every tagged release of every language" is in scope, written earliest release first. A language is not one target that moves; it is a sequence of snapshots, each one fixed and testable.

## Why grow languages this way

- **Each language teaches one generation of ideas.** Nib teaches what you cannot do without RAM or a stack. Oct adds I/O and carry chains. The next step, on an 8080-class chip, is 16-bit values and a real stack, which is roughly where C first became practical on microcomputers.
- **Small targets make exact checks cheap.** Nib's addition is checked on every pair of nibbles, and Oct's `u8` addition on all 65,536 byte pairs (`nib-iir-compiler` and `oct-iir-compiler` tests). Exhaustive checks like these do not survive contact with a large language.
- **The hardware and the language check each other.** The CPU's instruction set is measured from the compiler, and the compiler's output is run on three CPU models in lock step. A bug in either shows up as a disagreement.
- **They are useful as history.** A Nib program reads like modern code and runs on a 1971 instruction set. Reading the generated code next to the source shows why early programmers made the choices they did.

## Where this goes

The direction is to keep climbing: a language for each rung of the CPU ladder, each a little richer, until the platform can compile a real systems language to our own chips. The obvious candidate is C. The next post looks at exactly how far the repository is from that today, which turns out to be further than the existence of a C lexer and parser suggests.
