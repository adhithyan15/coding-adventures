---
title: How far are we from C?
date: 2026-12-12
excerpt: The repository has a C lexer, a C parser and a C frontend with a preprocessor. It would be easy to think only the preprocessor stands between us and real C. We tested that, and the gap is wider: the grammar, the type system, the route to our own CPUs and the CPUs themselves all have work to do.
---

# How far are we from C?

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

The long-term goal for our CPU family is that ordinary C compiles to chips we designed. The repository already contains `c-lexer`, `c-parser` and `c-to-semantic-ir` crates in Rust, and a generic preprocessor engine with a C dialect in progress. It is tempting to conclude that C already lexes and parses, and that only the preprocessor stands in the way. We tested that belief against the code. It does not hold, and the reasons are a useful map of what is left. Everything was checked against `origin/main` at `9a64a98004`.

## What exists

The C frontend is specified in `code/specs/SIR27-c-to-semantic-ir.md`. Its own title for the language it accepts is the **C integer-core subset**, and it is honest about the scope:

- **Top level:** a sequence of function definitions, nothing else.
- **Types:** the integer types (`char`, `short`, `int`, `long`, `signed`, `unsigned` and their combinations), the `<stdint.h>` fixed-width names and `size_t` as built-in keywords, and `float`/`double`, which are both treated as a 64-bit double.
- **Declarations:** one local variable per declaration with an optional initialiser, and fixed-size one-dimensional arrays.
- **Statements:** expression statements, `if`/`else`, `while`, `for`, `return` and blocks.
- **Expressions:** the full precedence cascade from `||` down to unary `- ~ !`, casts, calls and array indexing, with simple `=` assignment only.
- **Output:** a faithful `printf` for `%d`, `%i`, `%u`, `%f`, `%e` and `%g` with precision, and `putchar`.

Within that subset the frontend is careful. It assigns an exact integer type to every expression and inserts a conversion everywhere C's integer promotions and usual arithmetic conversions change a width, so `uint8_t c = a + b;` with 200 and 100 gives 44. A conformance test runs a corpus of programs three ways (the reference compiled by a system C compiler with `-fwrapv`, the generated Ruby and the generated C) and requires byte-identical output.

The whole grammar is 117 lines (`code/grammars/c/c.grammar`), and the token file is 128 (`code/grammars/c/c.tokens`).

## The probe

We wrote 28 small programs, each using one common C feature, and passed them to `try_parse_c` from the `c-parser` crate. The results:

| Result | Features |
|---|---|
| **Parsed** | a function with locals and arithmetic; a `for` loop over an initialised array; an `#include` line (the source-input parser skips directive lines) |
| **Parsed, but only by accident** | `break;` and `continue;`. They are not keywords in the token file, so each is read as an expression statement naming a variable. The frontend then rejects `break` as "use of undeclared variable" |
| **Rejected by the parser** | global variables, function prototypes, `int a, b;`, pointer declarations, `&` and `*` on values, `struct`, member access, `typedef`, `enum`, `++`, `+=`, `do`/`while`, `sizeof`, `const`, `static`, `char *` strings, two-dimensional arrays, the comma operator, variadic prototypes, K&R-style definitions |
| **Rejected by the lexer** | the conditional operator `? :`, `switch`/`case` and `goto` labels, because `?` and `:` are not tokens at all |

So three of the 28 parse as intended. That is not a defect in the parser: it does exactly what its grammar says, and the grammar's header lists pointers, structs, the preprocessor and `typedef` as deliberately excluded. It does mean that "C lexes and parses" is true only of a subset that most real C programs leave on their first line.

## The preprocessor is real, and partial

The preprocessor is the part furthest along relative to its scope. The PREP01 engine (`code/specs/PREP01-generic-source-preprocessor.md`) owns the shared hard parts once: the source map, include resolution with cycle and depth bounds, the conditional-compilation stack, non-recursive macro expansion and resource bounds. It was proven first on two non-C dialects of our small languages, MacroNib and MacroOct. The C dialect, according to the `c-to-semantic-ir` README, now handles object-like and function-like macros, local `#include "..."` files from declared roots, `#ifdef`, `defined`, a bounded subset of `#if` conditions and `#elif`, and narrow forms of stringizing and token pasting.

We confirmed that `#define N 3` followed by `return N;` compiles. We also found that `#include <stdio.h>` is now refused (only a quoted local path is accepted), although SIR27 still describes such lines as ignored. Full `#if` expressions, general stringizing and pasting, and system headers remain open. PREP01 also records a deliberate priority: the near-term work follows what MacroNib and MacroOct need, and completing C preprocessing is a long-term horizon.

## The other gaps, in the order you would hit them

**1. The grammar.** Everything in the "rejected" rows above has to be added: declarations at file scope, prototypes, declarator lists, pointers and the full declarator syntax, `struct`, `union` and `enum`, the missing statements (`switch`, `do`, `break`, `continue`, `goto`, labels) and the missing operators (`?:`, `++`, `--`, compound assignment, comma, `sizeof`, `->`, `.`, unary `&` and `*`), plus qualifiers and storage classes.

**2. `typedef`, the part that is not context-free.** In C, `T * x;` is a declaration if `T` names a type and a multiplication otherwise. A parser cannot decide without knowing which names are types at that point in the file. The current subset side-steps this by making the `<stdint.h>` names keywords and banning user `typedef`. Real C needs symbol-table feedback into tokenising or parsing. The repository's frontend contract (LANG84) forbids hand-written lexers but allows small hooks around the generated ones, so how to express this feedback inside the grammar-driven design is an open design question, not just more grammar rules.

**3. The type system and memory model.** The frontend's types are integers and one double. Pointers, arrays as values, pointer arithmetic, structs with layout and alignment, unions, function pointers, string literals as `char` arrays, 32-bit `float` rounding and multiple translation units are all out of scope today (SIR27, "Out of scope (v1)"). Pointers in particular are not a parsing feature; they require a model of addressable memory that the current target does not have.

**4. The route to our CPUs.** This is the gap that matters most for the CPU goal. C lowers to **Semantic IR**, whose backends emit host-language source: Ruby, C, Go, Rust, Python, JavaScript and TypeScript. Our compilers that reach machine code use a different IR, the interpreter IR (IIR), which feeds the native, WebAssembly, JVM, CLR, BEAM, VM and JIT backends and the historical-CPU backends. The two are separate on purpose: Semantic IR keeps enough of the source's structure to emit idiomatic code in another language, which a machine-oriented IR does not need to do. So the C frontend needs a second consumer of the same parse, not a replacement. There is no path from C to IIR today, so there is no path from C to a 4004, an 8008 or an Ingot chip. Those CPU backends are also early on the IIR route: the 4004 backend covers constants, returns, moves and global loads and stores, and the 8008 backend covers only constants and returns.

**5. The C library.** No standard headers exist for our targets. `printf` and `putchar` are recognised specially by the lowering pass. Even freestanding C needs a few headers and a startup sequence for each target.

**6. The hardware.** C requires an `int` of at least 16 bits and supports recursion, which needs a call stack in memory, and pointers, which need addressable RAM. Ingot-4 has none of these: 4-bit registers, no RAM and a 3-level return stack that wraps silently. Its successor Ingot-8 is planned with memory outside the netlist, and an 8080-class chip, with a real memory stack, is the first rung where conventional C fits comfortably. History agrees: one of the best-known early microcomputer C compilers, Ron Cain's Small-C of 1980, targeted the 8080, and even it was a deliberate subset.

## So what is the plan?

The direction, in a roadmap now in review, is to grow C the same way we grow everything else: in stages that each match a rung of the CPU ladder. A first dialect with static frames and no recursion for the Ingot-8 class, a stack-based C for the 8080 class, and freestanding C at 32 bits, each compiled through IIR and checked three ways: on the host through the existing Semantic IR path, on the instruction-set simulator, and on the netlist simulator. Random well-defined C programs are proposed as an extra source of tests. None of that is built yet.

The honest summary is that the repository has a careful, well-tested C *subset* frontend aimed at host languages, and a preprocessor engine that is real but partial. Between that and C running on our own chips are a much larger grammar, the `typedef` problem, pointers and a memory model, a route into the IR our CPU backends use, a small C library, and hardware with RAM and a stack. None of these is mysterious. Each is a brick, and we know how we like to build bricks.
