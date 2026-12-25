# NIB00 — Nib Language Specification

> Tracking: #21484 (0.2.x), epic #21471; #22963 (0.4.0).
>
> **Revision 0.4.0 (2026-12-25): port I/O built-ins (N18, #22963).** `port_read`,
> `port_write` and `ram_port_write` reach the MCS-4 ports (`RDR`, `WRR`, `WMP`).
> A new id, `nib.E29-port-selector`, refuses a selector that is not an in-range
> literal. A target without ports refuses such a program with
> `target.<name>.no-ports`. The run result gains the port event log (N11, N18).
>
> **Revision 0.3.0 (2026-12-14): owner decisions 14a and 14b accepted.** The
> conversion built-ins `lo`, `hi`, `widen` and `digit` (14a) and the refusal of
> unparenthesised mixing of the bitwise, shift and additive levels,
> `nib.E28-mixed-precedence` (14b), are normative (N17 is normative text). The
> reference interpreter (`nib-semantics`) implements both; the production frontend
> (`nib-type-checker` / `nib-iir-compiler`) implements both too, except `hi` on the Route A (Intel 4004) compiler IR, which has no shift and refuses `hi` cleanly (S22, #21520).
>
> **Revision 0.2.3 (2026-12-14): review revisions.** 0.2.1 closes an independent review of
> 0.2.0: literal typing is now an algorithm (N1), one id-precedence rule decides
> which refusal a violation gets, the E25 list is closed, lexical rules and
> implementation limits are stated (N15, N16), and the result of a run includes the
> final statics (N11).
>
> **Revision 0.2.0 (2026-12-14): normative semantics.** The section "Normative
> semantics (v1)" and the "Refusal catalogue" make this spec exact enough to build
> an independent reference interpreter. Where the older prose below is looser, the
> normative section wins. The older prose has been corrected where it contradicted
> the normative section (RAM size, `bcd` operators, `bool`, loop bounds, the
> grammar, the examples). The "Implementation status" table lists where the current
> frontend differs.

## Overview

Nib is a safe, statically-typed toy programming language designed to compile down to
Intel 4004 machine code. The name is a pun on "nibble" — the 4-bit quantity that is
the native data size of the 4004. You write Nib source code; the compiler produces a
binary image that can be burned to 4004 ROM.

### Why Nib Exists

The Intel 4004 (released November 1971) was the world's first commercial
microprocessor. Federico Faggin, Ted Hoff, and Stanley Mazor designed it at Intel for
the Busicom 141-PF desktop calculator. It was a 4-bit CPU with:

- 2,300 transistors
- 740 kHz clock speed
- 4-bit data registers
- 12-bit program counter (addresses 4 KB of ROM)
- A **3-level hardware call stack** (no software stack in RAM)
- 320 **nibbles** (160 bytes) of RAM and status storage in the modelled configuration — of which only 256 nibbles (128 bytes) are general-purpose data RAM
- 46 instructions

Writing software for the 4004 in raw assembly is error-prone:

- The programmer must manually track which registers are live
- Overflow behavior is implicit and easy to miss
- The 3-level stack constraint is not enforced by the assembler
- BCD arithmetic requires manual DAA (decimal adjust) instructions

Nib solves this by providing a higher-level language that:

1. **Defines overflow semantics exactly** — plain `+` and `-` wrap modulo 2^N, `+%` is
   the same wrap spelled explicitly, `+?` saturates, and `bcd +` is a decimal wrap
   (N2, N3)
2. **Must enforce hardware constraints statically** — call depth, static RAM, no
   recursion (the Safety Invariants, which a conforming compiler must check)
3. **Gives the compiler enough information** to generate correct 4004 code
4. **Reads like modern code** while producing code that would run on 1971 silicon

### Relationship to the Coding-Adventures Stack

Nib sits on top of the existing Intel 4004 simulator layer:

```
Logic Gates → Arithmetic → 4004 Gate-Level → 4004 Behavioral Simulator
                                                          ↑
Nib Source → [Lexer] → [Parser] → [Semantic Checker] → [4004 Code Generator] → ROM Binary
```

The diagram shows the 4004 path, specified in NIB01: 4004 assembly, then Intel HEX
for burning to ROM. It is not the only path. The same front end feeds other
backends (NIB02 WASM, NIB04 the LANG VM AOT chain, and the Ingot-4 target of
ING02), so the language is defined by the normative semantics below, not by any one
backend. A backend that supports a program must agree with the reference
interpreter (N14).

---

## Intel 4004 Hardware Constraints

Understanding these constraints is essential to understanding why Nib looks the way
it does.

### Register File

The 4004 has **16 registers**, each holding 4 bits (one nibble). They are numbered R0
through R15. Registers are also organized as 8 **register pairs** for 8-bit operations:

| Pair | High Register | Low Register |
|------|--------------|-------------|
| P0   | R0           | R1          |
| P1   | R2           | R3          |
| P2   | R4           | R5          |
| P3   | R6           | R7          |
| P4   | R8           | R9          |
| P5   | R10          | R11         |
| P6   | R12          | R13         |
| P7   | R14          | R15         |

A pair holds an 8-bit value: `pair_value = (R_high << 4) | R_low`.

### The Accumulator

Most arithmetic goes through a special register called the **accumulator** (A). It is
also 4 bits wide. The 4004 is an **accumulator architecture**: you load a value into
A, perform an operation, and the result is stored back in A.

This is very different from modern CPUs (x86, ARM, RISC-V) where any register can be
the destination of any instruction.

### Call Stack

The 4004 has a **hardware call stack** with exactly **3 levels**. When you call a
subroutine (JMS instruction), the 12-bit return address is pushed onto this stack.
When the subroutine returns (BBL instruction), the address is popped. There is no
software stack, no stack pointer, and no way to save more than 3 return addresses.

Consequence: **at most 3 return addresses can be pending at once**. Called from a
reset state, A calling B calling C calling D is three `JMS` pushes and fits. But Nib
programs are entered through a call into `main` (the harness's `JMS`), which
already occupies one level, so a fourth nested `JMS` would need a stack level that
does not exist.

Nib therefore requires the static call graph to have depth ≤ 2 edges from `main`
(one stack entry belongs to the harness's call into `main`, so `main → f → g` is
the deepest allowed: three pushes in all). See N10 for the exact definition.

### RAM

The 4004's RAM is organized in a hierarchy of banks → registers → characters. The
figures below are those of the **modelled configuration** used by the simulators and
by Nib; on real hardware the 256 main nibbles are one bank of four 4002 RAM chips
(each 4 registers × 16 characters):

```
4 banks × 4 registers/bank × 16 main characters/register = 256 nibbles (128 bytes)
4 banks × 4 registers/bank × 4 status characters/register = 64 nibbles (32 bytes)
Total: 320 nibbles = 160 bytes
```

Only the main characters are general-purpose storage. Status characters are
reserved for I/O and output latches. So the usable general RAM is:

```
256 nibbles = 128 bytes of main RAM
```

Nib limits static storage to **128 bytes (256 nibbles)**. An earlier draft said 160
bytes, counting status characters "as a safe upper bound"; that was not safe,
because a program could pass the check and still not fit in data RAM. The limit is
128 everywhere (N12, invariant 2).


### ROM

4 KB of ROM (4096 × 8-bit bytes). This holds the program code. Nib programs compile
to 4004 assembly and then to binary ROM images. The compiler must ensure the compiled
program fits within 4096 bytes.

### No Multiply, No Divide

The 4004 instruction set has **no multiplication or division instructions**. It has:
- ADD (add to accumulator with carry)
- SUB (subtract from accumulator with borrow)
- Complement (CMA) and carry control (CLC, STC, CMC)
- Rotate (RAL/RAR — rotate accumulator left/right through carry)
- Decimal adjust (DAA) and increment/decrement (IAC, DAC, INC, ISZ)

There are **no AND, OR or XOR instructions** on the 4004. (`ANL`, `ORL`, `XRL` and
`DJNZ` are Intel 8051 mnemonics, not 4004 ones.) A target synthesises Nib's `&`,
`|` and `^` from several instructions.

Multiplication requires a software loop; division requires long division in software.
Both are expensive in ROM and RAM. Nib v1 omits these operations entirely.

---

## Type System

Nib has exactly four types. This minimal type system reflects the 4004's native data
sizes.

### `u4` — Unsigned 4-bit Integer

- Storage: 1 nibble (one 4004 register, R0–R15)
- Range: 0 to 15 (inclusive)
- Operations: `+`, `-`, `+%`, `+?`, `&`, `|`, `^`, `~`, `<<`, `>>`, comparisons (see N2, N4)

The 4004's natural word size. Most BCD digits, nibble masks, and small counters fit
in u4. Plain `+` and `-` wrap modulo 16, exactly as `+%` does; `+?` saturates at 15 (N2).

### `u8` — Unsigned 8-bit Integer

- Storage: 1 register pair (two nibbles in adjacent registers, e.g. R0:R1 = P0)
- Range: 0 to 255 (inclusive)
- Operations: same as u4, but multi-step on the 4004

An 8-bit quantity. Useful for byte addresses, loop trip counts up to 255, and
accumulating two BCD digits. The 4004 handles 8-bit values by operating on each
nibble separately, then combining them.

### `bcd` — Binary-Coded Decimal

- Storage: 1 nibble (same as u4)
- Range: 0 to 9. The values 10 to 15 do not exist; an out-of-range literal is a compile error (N1)
- Operations: `+` (decimal wrap), `+?` (saturate at 9), comparisons. Nothing else (N3)

BCD is the 4004's raison d'être. The original Busicom calculator stored each decimal
digit in one BCD nibble. The 4004's `DAA` instruction adjusts the result of an ADD
to keep the value in the 0–9 range.

In Nib, `bcd +` is `(a + b) mod 10`: an ADD followed by DAA, carry discarded. You do
not write DAA yourself. Out-of-range BCD literals (e.g. `bcd = 10`) are rejected at
compile time. `-`, `+%` and the bit operators are refused on `bcd` (N3).

### `bool` — Boolean

- Storage: 1 nibble (stored as 0 for false, 1 for true)
- Range: `true` (1) or `false` (0)
- Operations: `!`, `&&`, `||`, `==`, `!=`; produced by comparisons

The 4004 has no dedicated boolean type. A `bool` is stored in a nibble holding
exactly 0 (false) or 1 (true); no other value exists (N1). Numbers are never
`bool`, and `bool` is never a number: there is no implicit conversion either way.
The compiler generates test-and-branch sequences for logical operators.

---

## Operators

### Arithmetic Operators

| Operator | Name              | Types        | Description                                      |
|----------|-------------------|--------------|--------------------------------------------------|
| `+`      | Add               | u4, u8, bcd  | u4/u8: wraps modulo 2^N, same as `+%`. bcd: decimal wrap (mod 10). |
| `-`      | Subtract          | u4, u8       | Wraps modulo 2^N (`0 - 1` is 15 or 255). Not on bcd. |
| `+%`     | Wrapping Add      | u4, u8       | Add, then reduce modulo 2^N. Not on bcd.         |
| `+?`     | Saturating Add    | u4, u8, bcd  | Add, then clamp to the type maximum (15, 255, 9).|

Note: `*`, `/` and `%` are reserved tokens but **not available in v1** (they are refused, `nib.E25-not-in-v1`). See "What Is NOT in Nib v1". Exact rules: N2 to N4.

### Bitwise Operators

| Operator | Name              | Types        | Description                                      |
|----------|-------------------|--------------|--------------------------------------------------|
| `&`      | Bitwise AND       | u4, u8       | No single 4004 instruction; a target synthesises it. |
| `\|`     | Bitwise OR        | u4, u8       | No single 4004 instruction; a target synthesises it. |
| `^`      | Bitwise XOR       | u4, u8       | No single 4004 instruction; a target synthesises it. |
| `~`      | Bitwise NOT       | u4, u8       | CMA (complement accumulator) on the 4004.        |
| `<<`, `>>` | Shift left/right | u4, u8      | Logical; a count of N or more gives 0 (N4).      |

### Comparison Operators

| Operator | Name              | Result | Description                                      |
|----------|-------------------|--------|--------------------------------------------------|
| `==`     | Equal             | bool   | Implemented via SUB + zero check.               |
| `!=`     | Not Equal         | bool   | Implemented via SUB + non-zero check.           |
| `<`      | Less Than         | bool   | Implemented via SUB + carry check.              |
| `>`      | Greater Than      | bool   | Implemented via SUB with operands swapped.       |
| `<=`     | Less or Equal     | bool   | Combination of == and <.                        |
| `>=`     | Greater or Equal  | bool   | Combination of == and >.                        |

### Logical Operators

| Operator | Name              | Result | Description                                      |
|----------|-------------------|--------|--------------------------------------------------|
| `&&`     | Logical AND       | bool   | Short-circuit: right not evaluated if left false.|
| `\|\|`   | Logical OR        | bool   | Short-circuit: right not evaluated if left true. |
| `!`      | Logical NOT       | bool   | Negates a boolean value. `bool` only.            |

### Operator Precedence Table

Listed from lowest precedence (evaluated last) to highest (evaluated first):

| Level | Operators           | Associativity |
|-------|---------------------|---------------|
| 1     | `\|\|`              | Left          |
| 2     | `&&`                | Left          |
| 3     | `==`, `!=`          | Left          |
| 4     | `<`, `>`, `<=`, `>=`| Left          |
| 5     | `+`, `-`, `+%`, `+?`| Left          |
| 6     | `<<`, `>>`          | Left          |
| 7     | `&`, `\|`, `^`      | Left          |
| 8     | `!`, `~` (unary)    | Right (prefix)|
| 9     | Primary             | —             |

(`*` and `/` had level 7 in the first draft and are removed with v1; N6 is the
normative statement of this table, including the refusal of mixing levels 5, 6 and
7 without parentheses, `nib.E28-mixed-precedence`.)

---

## Grammar Reference

The complete grammar in EBNF notation. **This EBNF is normative.** It matches `code/grammars/nib/nib.grammar`
once `while_stmt` **and `mul_expr`** are removed from that file (N13; the file's
`shift_expr` then takes `bitwise_expr` operands, as below). The refusals that no
grammar rule can express (E28 and the E01 to E24 checks) are stated in N1 to N11:

```
program       = { top_decl } ;

top_decl      = const_decl | static_decl | fn_decl ;

const_decl    = "const" NAME ":" type "=" expr ";" ;
static_decl   = "static" NAME ":" type "=" expr ";" ;

fn_decl       = "fn" NAME "(" [ param_list ] ")" [ "->" type ] block ;
param_list    = param { "," param } ;
param         = NAME ":" type ;

block         = "{" { stmt } "}" ;

stmt          = let_stmt
              | assign_stmt
              | return_stmt
              | for_stmt
              | if_stmt
              | expr_stmt
              ;

let_stmt      = "let" NAME ":" type "=" expr ";" ;
assign_stmt   = NAME "=" expr ";" ;
return_stmt   = "return" expr ";" ;
for_stmt      = "for" NAME ":" type "in" expr ".." expr block ;
if_stmt       = "if" expr block [ "else" block ] ;
expr_stmt     = expr ";" ;

type          = "u4" | "u8" | "bcd" | "bool" ;

expr          = or_expr ;
or_expr       = and_expr { "||" and_expr } ;
and_expr      = eq_expr { "&&" eq_expr } ;
eq_expr       = cmp_expr { ( "==" | "!=" ) cmp_expr } ;
cmp_expr      = add_expr { ( "<" | ">" | "<=" | ">=" ) add_expr } ;
add_expr      = shift_expr { ( "+" | "-" | "+%" | "+?" ) shift_expr } ;
shift_expr    = bitwise_expr { ( "<<" | ">>" ) bitwise_expr } ;
bitwise_expr  = unary_expr { ( "&" | "|" | "^" ) unary_expr } ;
unary_expr    = ( "!" | "~" ) unary_expr | primary ;
primary       = INT_LIT
              | HEX_LIT
              | "true"
              | "false"
              | call_expr
              | NAME
              | "(" expr ")"
              ;
call_expr     = NAME "(" [ arg_list ] ")" ;
arg_list      = expr { "," expr } ;
```

---

## Safety Invariants

The Nib compiler must statically enforce the following invariants. A program that
violates any of these is rejected at compile time with the refusal id of the
catalogue (and a descriptive message).

### 1. Call Depth ≤ 2

The Intel 4004 has a 3-level hardware call stack. One level is occupied by the
harness's call into `main` (the return address out of `main`). This leaves 2 levels
for nested calls.

The compiler builds a **static call graph** — a directed graph where an edge from
function A to function B means "A calls B". It then computes the longest path, in
edges, starting at `main`. If this path has more than 2 edges, compilation fails
(`nib.E16-call-depth`). `main` is at depth 0; `main → f → g` is depth 2 and
allowed (N10).

Example (rejected):
```nib
fn main() { step1(); }
fn step1() { step2(); }
fn step2() { step3(); }   // main → step1 → step2 → step3: depth = 3 — ERROR
fn step3() { }
```

### 2. Static RAM ≤ 128 Bytes

The total size of all `static` variable declarations must not exceed 128 bytes (256
nibbles), the 4004's general data RAM (N12): statics alone never exceed data RAM, and
the target refuses programs whose locals and temporaries do not fit. The compiler
sums the sizes of all static variables:

- `u4` = 1 nibble
- `u8` = 2 nibbles
- `bcd` = 1 nibble
- `bool` = 1 nibble

If the total exceeds 256 nibbles, compilation fails (`nib.E17-static-ram`).

### 3. No Recursion

A function may not call itself, directly or indirectly. The compiler checks the static
call graph (all functions, reachable or not) for cycles. Any cycle (even indirect:
A→B→A) is a compile error (`nib.E15-recursion`). Any call of `main`, including
`main` calling itself, is `nib.E22-call-main` (N10).

Recursion would require a software stack (to save local state across recursive calls),
which requires RAM that the 4004 does not have in useful quantity. And even if it did,
the 3-level hardware stack would overflow after 3 recursive calls.

### 4. No Heap

Nib has no dynamic memory allocation — no `malloc`, no `new`, no garbage collector.
All memory is either:
- **Stack-allocated**: `let` variables in function bodies (allocated in registers)
- **Static**: `static` variables (data RAM on the 4004, registers on Ingot-4; allocated at link time)
- **Literals**: constant values embedded in ROM

This matches the 4004's memory model exactly.

### 5. Loop Bounds Must Be Const or Literal

For loops must have bounds that are constant expressions (N8; `nib.E18-for-bound-nonconst`):

```nib
// Allowed — literal bounds:
for i: u4 in 0..8 { ... }

// Allowed — const bounds:
const COUNT: u4 = 8;
for i: u4 in 0..COUNT { ... }

// Rejected — variable bounds:
let n: u4 = 3;
for i: u4 in 0..n { ... }  // ERROR: n is a `let`, not const
```

This restriction exists because the 4004's ISZ (increment and skip if zero) loop
pattern requires the trip count to be loaded into a register at loop entry. If the bound is
a variable, computing the trip count requires subtraction and potentially overflow
checks, which eat precious instructions and registers.

---


## Normative semantics (v1)

**Revision 0.3.0, 2026-12-14.** This section, the "Refusal catalogue" and the
corrected "Example Programs" are *normative*. They are written so that an
independent reference interpreter can be built from them alone, and so that every
rule is checkable by a test. Where the earlier prose in this document (Overview,
hardware background, "Type System", "Operators") is looser than this section, this
section wins. Where NIB01, NIB02, NIB04 or the grammar file disagree with this
section, this section wins (see "Implementation status" for the current
differences). The token file `code/grammars/nib/nib.tokens` is normative for the
lexical level (N15), with one carve-out: the keyword list is `nib.tokens` plus
`u4 u8 bcd bool break continue`, and for those six this document wins until
`nib.tokens` is updated (tracked in #21486).

Words used for assurance follow VER31 section 4: a rule here is *tested* when a
conformance program exercises it, and *exhaustive* only when a claim states
`"domain": "full"` (which VER31 says no report can emit today). This document claims
nothing above *tested*. The intended evidence is in "Assurance targets" (N14).

**Owner decisions 14a and 14b.** Two language changes were proposed in revision
0.2.1 and accepted by the owner on 2026-12-14: **14a** (four conversion built-ins)
and **14b** (mixing `& | ^`, shifts and `+ - +% +?` without parentheses is
refused). They are ordinary normative text from revision 0.3.0 on. N17 states both
in full; N1, N6, N7, N10 and the refusal catalogue carry the same rules in their
own places.

Decisions of record (owner, 2026-12-14) that this section implements:

| # | Decision | Where it lands |
|---|----------|----------------|
| D1 | Division by zero is a defined value, RISC-V style. Moot in v1 because `/` and `%` are not in v1. | N13 |
| D2 | Plain `+` and `-` wrap silently modulo 2^N, exactly like `+%`. `+?` stays saturating. | N2 |
| D3 | The spec wins over the implementation: `while`, `*`, `/` and `%` are removed from the implementation. v1 has constant-bound `for` loops only. | N13, `nib.E25` |
| D4 | Reference semantics is a Rust interpreter over the typed Nib AST, independent of the compiler, built first. Then a Warrant model of the `u4`/`u8` operator kernel, checked against it on every pair. A full Warrant machine model follows after #20810 and #20811. | N14 |
| D5 | (ING02 section 11.2) Statics live in registers on Ingot-4; `bcd` arithmetic is refused on Ingot-4; the Ingot-4 ROM is 256 bytes. | N12 |

### N1. Values and types

Every expression has exactly one static type, one of `u4`, `u8`, `bcd`, `bool`, or
"no value" (the result of calling a function declared without `->`). There are no
implicit conversions between types and no cast operator. v1 has no conversion at
all except the four built-ins `lo`, `hi`, `widen` and `digit` (N17). Apart from
`lo` and `hi` there is no narrowing, so a `u8` value becomes a `u4` only that way.

| Type | Values | Notes |
|------|--------|-------|
| `u4` | the integers 0 to 15 | |
| `u8` | the integers 0 to 255 | |
| `bcd` | the integers 0 to 9 | The values 10 to 15 do not exist. No operation may produce them (N3). |
| `bool` | `0` (`false`) or `1` (`true`) | Canonical: no other value exists. To a harness, `false` is 0 and `true` is 1. |

#### Literal typing (an algorithm)

A decimal literal (`INT_LIT`, for example `42` or `007`) or hex literal (`HEX_LIT`,
`0x2A`: a lowercase `0x` then hex digits of either case, N15) is an *untyped
literal token*. `true` and `false` are `bool` literals and are not covered here.
An integer literal takes its type by the following algorithm, which is the whole
rule; there is no other typing of literals.

*Definitions.* A **literal-only subexpression** is an expression whose leaves are
all integer literal tokens and whose operators are only: parentheses, prefix `~`,
and the binary operators `+`, `-`, `+%`, `+?`, `&`, `|`, `^`, `<<`, `>>`.
Comparisons, `&&`, `||`, `!`, names (a `const` name has a type, so it is not a
literal), and calls are not literal-only. A **maximal literal-only subexpression**
(MLS) is a literal-only subexpression that is not part of a larger literal-only
subexpression. A bare literal is an MLS. A literal-only subexpression of the
parse tree is never split: `(15 + 1)`, `~0` and `1 << 4` are each one MLS.

*Step 1: choose one type T for each MLS.* The first rule that applies wins.

1. **Sibling.** If the MLS is an operand of a binary operator (arithmetic,
   bitwise, shift, `==`, `!=`, or an ordering comparison) and the other operand is
   not an MLS, the MLS takes the type of that other operand (its *sibling*).
2. **Expected type.** Otherwise, if the MLS stands where a type is expected (the
   initialiser of `let`, `const` or `static`; the right side of `=`; a call argument,
   where the expected type is the parameter's type; a `return` value, where it is
   the function's return type; a `for` bound, where it is the loop variable's
   type), it takes the expected type. An `if` condition, an operand of `&&`, `||`
   or `!` expects `bool`.
3. **Default.** Otherwise it is `u8`. This covers an expression statement, and a
   comparison whose two operands are both MLSs (neither supplies a type to the
   other, and a comparison gives its operands no expected type): `3 < 4` is
   compared as `u8`.

If the chosen T is `bool` (a `bool` sibling, or a `bool` expectation) the MLS has
no integer type. It is refused with the id the surrounding position gives (next
subsection) and none of its tokens is range-checked. If the sibling is a void call
("no value"), the id is `nib.E23-void-value` and the literal is not reported. If
the expected type is "no value" (a `return` with a value in a void function, N10),
the id is `nib.E05-return-type` and none of its tokens is range-checked: for
example `fn f() { return 300; } fn main() -> u8 { return 0; }` is E05, not E01.

*Step 2: one type for the whole MLS.* T is given to every literal token and every
operator inside the MLS. The MLS is evaluated entirely in T, so its arithmetic
wraps modulo 2^N (or follows the `bcd` rules, N3) exactly as N2 to N4 say for
operands of type T. The type does not change at a parenthesis or a `~`.

*Step 3: range-check each token.* Every literal token is checked on its own
against T, before any operator runs; a token that does not fit is
`nib.E01-literal-range`. A literal too large for any type (2^64 or more) is also
`nib.E01-literal-range`, never a panic. Wrapping in an operator is not an error: a
sum of two in-range tokens that is too big simply wraps.

There is no unary minus in v1, so `-1` is a syntax error (`nib.E26-syntax`).

Worked results (each row is a test; `x` is a variable of the stated type):

| Program text | Which MLS, and its type | Result |
|--------------|-------------------------|--------|
| `let x: u4 = 0; if x == 15 + 1 { ... }` | `15 + 1` is an MLS; its sibling `x` is `u4`, so the type flows down to `u4`. Tokens 15 and 1 each fit `u4`. | `15 + 1` is 16 mod 16 = 0, so `x == 0` is **true** for `x = 0` (and false for `x = 1`). Not an error. |
| `x + (15 + 1)`, `x: u4 = 5` | `(15 + 1)` is an MLS; sibling `x` is `u4`. | `(15 + 1)` is 0, so the sum is 5 + 0 = 5. |
| `x + (15 + 1)`, `x: u8 = 5` | the same MLS is now `u8`. | 16, so the sum is 5 + 16 = 21. |
| `x < ~0`, `x: u4 = 15` | `~0` is an MLS; sibling `x` is `u4`; `~0` is 15. | `15 < 15`, **false**. |
| `x < ~0`, `x: u8 = 15` | `~0` is `u8`, so 255. | `15 < 255`, **true**. |
| `x << 16`, `x: u4` | the count `16` is an MLS; sibling `x` is `u4`; the token 16 does not fit `u4`. | `nib.E01-literal-range`. |
| `x << 15`, `x: u4 = 9` | the count `15` is `u4` and fits. | A count of N = 4 or more gives 0 (N4), so the result is 0. |
| `x << 16`, `x: u8 = 9` | the count `16` is `u8` and fits. | 16 is 8 or more, so the result is 0. |
| `3 < 4` | both operands are MLSs: rule 3, so both are `u8`. | true. |
| `256 > 255` | both `u8`; the token 256 does not fit. | `nib.E01-literal-range`. |
| `let a: u8 = 200 + 100;` | `200 + 100` is an MLS; expected `u8`; both tokens fit. | 300 mod 256 = 44. |
| `let a: u4 = 15 + 1;` | expected `u4`; both tokens fit. | 0. |
| `let a: u4 = 16 + 0;` | expected `u4`; the token 16 does not fit. | `nib.E01-literal-range`. |
| `let b: bcd = 7 + 5;` | expected `bcd`; both tokens fit. | 2 (N3). |
| `let b: bcd = ~0;` | expected `bcd`; `~` is not defined on `bcd`. | `nib.E03-operator-type`. |
| `let a: u4 = ~0;` | expected `u4`. | 15. |
| `let b: bool = 1 + 1;` | expected `bool`: no integer type. | `nib.E02-type-mismatch` (initialiser). |
| `x + 1 + 2`, `x: u4 = 15` | parses as `(x + 1) + 2`; each literal is its own MLS and takes the type of its sibling (`x`, then `x + 1`), both `u4`. | (15 + 1) mod 16 = 0, then 0 + 2 = 2. |

A constant expression (used in N8 and N9) is a literal, `true`, `false`, a `const`
name, or an operator or parenthesis applied to constant expressions, typed by this
algorithm and then by the ordinary rules. A function call is never constant.

#### Which id is reported (id precedence)

A single violation must give a single id. The rule is: **the position gives the id,
and E02 is only for an initialiser, an assignment, a `for` bound, or an operand pair
whose types differ.**

| Position | Id when the value's type is wrong |
|----------|-----------------------------------|
| `if` condition | `nib.E04-condition-not-bool` |
| `return e;` | `nib.E05-return-type` |
| call argument (a function, or a built-in) | `nib.E08-arg-type` |
| operand of an operator whose type the operator does not accept at all | `nib.E03-operator-type` |
| the two operands of one operator, each acceptable by itself but of different types | `nib.E02-type-mismatch` |
| initialiser of `let`, `const`, `static`; right side of `=`; a `for` bound | `nib.E02-type-mismatch` |

Further rules, which together make the id of any single violation unique:

* **Operator domain before operand pair.** If an operand's type is outside the
  operator's domain (for example `bool` for `+`, an integer for `&&`), the id is
  `nib.E03-operator-type`, whatever the other operand is. E02 applies only when both
  operand types are individually acceptable and differ (`u4 == u8`, `u8 == bool`).
* **An erroneous expression has no type.** Once a subexpression is refused, no
  further id is reported for the positions around it. So `let u: u8 = t + 1;` with
  `t: bool` is `E03` (the `+`), not also E02 for the initialiser.
* **A void call is not a type mismatch.** A call of a void function used as a value
  is `nib.E23-void-value` in every position, `return g();` included (E23, not E05),
  and as the operand of an operator (`g() + 1`: E23, and the literal `1` is not
  reported); a name or function that does not exist is E09 or E10 in every
  position.
* **A `bool` sibling of an integer literal under `==` or `!=`** is E02, the operand
  pair rule: `if t == 1` with `t: bool` is E02, the same as `a == true` with
  `a: u8`. (Under `+`, `<` and the other operators `bool` is outside the domain, so
  it is E03.)
* **A literal-only subexpression with no integer type** (Step 1) takes the position's
  id, never E01.

Derived ids (each is a catalogue test):

| Program text | Id | Why |
|--------------|----|-----|
| `f(1)` where the parameter is `bool` | `nib.E08-arg-type` | argument position |
| `if 1 && true { }` | `nib.E03-operator-type` | `&&` takes only `bool`; `1` is an integer operand |
| `!5` | `nib.E03-operator-type` | `!` takes only `bool` |
| `let u: u8 = t + 1;` with `t: bool` | `nib.E03-operator-type` | `+` is not defined on `bool`; no E02 follows |
| `let b: bool = 1;` | `nib.E02-type-mismatch` | initialiser |
| `a = true;` with `a: u8` | `nib.E02-type-mismatch` | assignment |
| `if 1 + 1 { }` | `nib.E04-condition-not-bool` | condition position |
| `return 1;` in a `-> bool` function | `nib.E05-return-type` | return position |
| `a == b` with `a: u4`, `b: u8` | `nib.E02-type-mismatch` | operand pair |
| `a < b` with `a: bool`, `b: bool` | `nib.E03-operator-type` | `<` is not defined on `bool` |
| `if t == 1 { }` with `t: bool` | `nib.E02-type-mismatch` | operand pair; `==` accepts both types, they differ |
| `let x: u8 = g() + 1;` with `g` void | `nib.E23-void-value` | no value; the literal is not reported |
| `for i: u8 in 0..true { }` | `nib.E02-type-mismatch` | `for` bound |
| `for i: bool in false..true { }` | `nib.E19-for-var-type` | the loop variable type is the only violation (N8) |

### N2. Integer arithmetic (`u4`, `u8`)

Let N be 4 for `u4` and 8 for `u8`, and M = 2^N (so M is 16 or 256). Both operands
of a binary operator must have the same type T (after literal typing, N1); the
result has type T. All results are in 0 to M-1.

| Op | Result | Notes |
|----|--------|-------|
| `a + b` | `(a + b) mod M` | Wraps silently (D2). No warning is required. Identical to `+%`. |
| `a - b` | `(a - b) mod M`, taken in the non-negative range | `0 - 1` is `M-1`: 15 for `u4`, 255 for `u8`. Wraps silently (D2). |
| `a +% b` | `(a + b) mod M` | Explicit wrap. Same value as `+`. |
| `a +? b` | `min(a + b, M-1)` | Saturates at the type maximum: 15 for `u4`, 255 for `u8`. |

There is **no saturating subtract** in v1 (no `-?` token). `-` never saturates.
There is no unary minus. `+` and `+%` are the same operation; the spelling `+%`
documents intent and the two must never differ in value.

Worked values (each row is a test; the operands are typed as the second column
says, for example by `let r: u4 = 15 + 1;`, N1):

| Expression | Typed as | Result |
|------------|----------|--------|
| `15 + 1` | `u4` | 0 |
| `0 - 1` | `u4` | 15 |
| `0 - 1` | `u8` | 255 |
| `200 + 100` | `u8` | 44 |
| `15 +% 15` | `u4` | 14 |
| `15 +? 1` | `u4` | 15 |
| `250 +? 10` | `u8` | 255 |
| `7 +? 8` | `u4` | 15 |
| `3 - 5` | `u8` | 254 |

### N3. `bcd`

`bcd` is a single decimal digit 0 to 9. The *only* operators defined on `bcd`
values are:

| Op | Meaning |
|----|---------|
| `a + b` | **Decimal wrap**, as `ADD` followed by `DAA` with the carry discarded: the result is `(a + b) mod 10`. `9 + 1` is 0, `7 + 5` is 2, `9 + 9` is 8. |
| `a +? b` | **Saturate at 9**: the result is `min(a + b, 9)`. `9 +? 1` is 9, `7 +? 5` is 9, `4 +? 3` is 7. |
| `==`, `!=`, `<`, `>`, `<=`, `>=` | Ordinary integer comparison of the two digits. Both operands must be `bcd`. Result `bool`. |

`bcd` can also be assigned, passed, returned, stored in a `static`, and used as a
`for` variable type. Every other operator applied to a `bcd` operand is refused
with `nib.E03-operator-type`: `-`, `+%`, `&`, `|`, `^`, `~`, `<<`, `>>`. (Rationale:
the 4004 has no decimal subtract, and `+%` or a bit operation on a digit could
manufacture 10 to 15, which are not `bcd` values.) A program that needs a
carry-out reads it with a comparison, as in Example 1. That is the cost of `bcd +`
being a mod-10 wrap: the carry is lost, and must be recovered by comparing the
result with an operand (`s < a`), and there is no decimal subtract.

A `bcd` expression can never have a value outside 0 to 9; a conforming
implementation must not let one escape, in a variable, a static, a parameter, a
return value or the exit code. (`digit` is the only `bcd` conversion
and it is total, because every `bcd` value is a valid `u4`; no conversion *to*
`bcd` exists, because it would be partial.)

### N4. Bitwise operators and shifts (`u4`, `u8`)

| Op | Meaning | Types |
|----|---------|-------|
| `a & b`, `a \| b`, `a ^ b` | bit-wise AND, OR, XOR of N-bit operands | both operands the same type T, result T |
| `~a` | `(M-1) - a`, that is, all N bits flipped | `u4` or `u8`; result same type |
| `a << n` | `(a * 2^n) mod M` when n < N; **0 when n >= N** | `a` is T, `n` is also T (a literal count takes T by N1), result T |
| `a >> n` | `floor(a / 2^n)` when n < N; **0 when n >= N** | same |

Shifts are logical (zero-fill), never arithmetic. A shift count of N or more gives
0 and is *not* an error and *not* a wrap of the count (so `1 << 8` as `u8` is 0,
and `a << 4` as `u4` is 0). A shift count is never reduced modulo N. A count is a
`T` value, so on a `u4` the largest count that can be written is 15 and `x << 16`
is `nib.E01-literal-range` (N1), while `x << 15` is 0. Bits shifted out of the top
are discarded: as `u4`, `9 << 1` is 2; as `u8`, `255 << 4` is 240.
Worked values: `~5` as `u4` is 10; `~5` as `u8` is 250; `0xAB >> 4` as `u8` is 10
(171 divided by 16, rounded down); `1 << 7` as `u8` is 128; `1 << 8` as `u8` is 0;
`15 >> 4` as `u4` is 0.

`bool` is not a bitwise or shift type: `&`, `|`, `^`, `~`, `<<`, `>>` on `bool`
operands are `nib.E03-operator-type`. Use `&&`, `||`, `!` (N5).

### N5. Comparisons and logic

* `==`, `!=`, `<`, `>`, `<=`, `>=` take two operands of the **same** type (after
  literal typing). Comparison is unsigned integer comparison, never signed. The
  result has type `bool` (not the operand type). Operands of mixed type
  (`u4` against `u8`) are `nib.E02-type-mismatch`.
* `==` and `!=` also accept two `bool` operands. `<`, `>`, `<=`, `>=` on `bool`
  are `nib.E03-operator-type`.
* A comparison is an ordinary `bool` expression, so `let b: bool = x > y;`,
  `return x > y;` in a `-> bool` function, and passing `x > y` to a `bool`
  parameter are all legal.
* `a < b < c` parses as `(a < b) < c`, which gives `<` a `bool` operand, and is
  `nib.E03-operator-type` whatever `c` is (the operator domain rule, N1).
* `&&` and `||` take two `bool` operands and give `bool`. They **short-circuit**:
  in `a && b`, if `a` is `false` then `b` is not evaluated at all (no call in `b`
  runs, no static it modifies changes); in `a || b`, if `a` is `true` then `b` is
  not evaluated. Test programs, with this shared prelude:

  ```nib
  static hits: u8 = 0;
  fn bump() -> bool { hits = hits + 1; return true; }
  ```

  | `main` body | Result | Final `hits` | What it shows |
  |-------------|--------|--------------|---------------|
  | `if false && bump() { return 9; } return hits;` | 0 | 0 | `bump` is skipped; had it run, `r` and `hits` would both be 1 |
  | `if true \|\| bump() { return hits; } return 9;` | 0 | 0 | `bump` is skipped; had it run, `hits` would be 1 |
  | `if true && bump() { return hits; } return 9;` | 1 | 1 | the right operand runs when the left does not decide |
  | `if false \|\| bump() { return hits; } return 9;` | 1 | 1 | likewise |

  (Each `main` is `fn main() -> u8 { BODY }`.)

* `!` takes a `bool` and gives `bool`. `!x` where `x` is `u4`, `u8` or `bcd` is
  `nib.E03-operator-type`; so is `&&` or `||` on a non-`bool` operand, and `!5`.
* An `if` condition must have type `bool`; `if 5 { }` and `if x { }` with an
  integer `x` are `nib.E04-condition-not-bool`.

### N6. Precedence, parentheses and evaluation order

Precedence, lowest to highest (this is the grammar's structure, and it is
normative; note that `&`, `|`, `^` bind *tighter* than `+` and the shifts,
unlike C):

| Level | Operators | Associativity |
|-------|-----------|---------------|
| 1 | `\|\|` | left |
| 2 | `&&` | left |
| 3 | `==`, `!=` | left |
| 4 | `<`, `>`, `<=`, `>=` | left |
| 5 | `+`, `-`, `+%`, `+?` | left |
| 6 | `<<`, `>>` | left |
| 7 | `&`, `\|`, `^` (one level, no precedence among the three) | left |
| 8 | `!`, `~` (prefix) | right |
| 9 | literals, names, calls, `( expr )` | |

**Mixing levels 5, 6 and 7 is refused.** The grammar would parse
`a + b & c` as `a + (b & c)`, and `a & b + c` as `(a & b) + c`, which is not what a
reader used to C expects. An expression in which an operator of one of the levels
5, 6, 7 is a direct, unparenthesised operand of an operator of a different one of
those three levels is `nib.E28-mixed-precedence`. Parentheses
fix it: `a + (b & c)` and `(a + b) & c` are accepted. Within one level the
operators are still left-associative and mixing is fine: `a + b - c` is
`(a + b) - c`, `a & b | c` is `(a & b) | c`, `a << 1 << 2` is `(a << 1) << 2`.
Unary `~` and `!` and the comparison and logical levels are not part of the rule:
`~a & b`, `a + ~b`, `a + b < c & d` (two separate operands of `<`, no parent and
child between levels 5 and 7) are accepted. E28 is a property of the syntax tree
alone: it applies to every expression in the program, including one whose typing is
skipped (for example the bounds of a `bool` loop, N8). The refusal id reported for a
program that also has another violation is unspecified, as for any program with
more than one violation (catalogue preamble).

A parenthesised expression has exactly the value and type of the expression inside
it, whatever that expression is (an implementation that keeps only the first
variable inside the parentheses is wrong).

**Evaluation order is left to right, everywhere.** The left operand of a binary
operator is evaluated, and its value *read*, before the right one is evaluated.
The arguments of a call are evaluated in order, first to last, before the call
runs, and each argument's value is fixed at the moment it is evaluated. In `x = e;`
the expression `e` is evaluated, then stored. Only function calls and the port
operations of N18 can have side effects (a call by assigning to statics or by
using a port), so the order is observable through them.

Test programs (result, then final statics, as N11 defines):

```nib
static s: u8 = 0;
fn a() -> u8 { s = s + 1; return s; }
fn b() -> u8 { s = s + 10; return s; }
fn main() -> u8 { return a() - b(); }
```

Result 246, final `s` = 11. `a()` runs first: `s` becomes 1 and it returns 1.
`b()` then runs: `s` becomes 11 and it returns 11. `1 - 11` wraps to 246. The
reverse order (`b()` first: `s` 10, returns 10; then `a()`: `s` 11, returns 11,
and `11 - 10`) would give 1.

```nib
static s: u8 = 1;
fn f() -> u8 { s = 10; return 5; }
fn main() -> u8 { s = s + f(); return s; }
```

Result 6, final `s` = 6. The left operand `s` is read first (1), then `f()` runs
(`s` becomes 10, returns 5), so the sum is 1 + 5 = 6 and is stored in `s`. Reading
the right operand first would give 10 + 5 = 15.

```nib
static s: u8 = 1;
fn f() -> u8 { s = 10; return 5; }
fn g(a: u8, b: u8) -> u8 { return a - b; }
fn main() -> u8 { return g(s, f()); }
```

Result 252, final `s` = 10. The first argument `s` is evaluated to 1 before `f()`
runs; the second is 5; `g` computes `1 - 5`, which wraps to 252. Evaluating the
second argument first would give `10 - 5` = 5.

### N7. Variables, scope and assignment

* `const NAME: T = e;` is a named constant. `static NAME: T = e;` is a mutable
  global. `let NAME: T = e;` is a mutable local. Function parameters are mutable
  locals (the caller's value is copied in; assigning to a parameter never changes
  the caller).
* A `const` cannot be assigned: `nib.E13-assign-const`. A `for` variable cannot be
  assigned: `nib.E14-assign-loop-var`. A `let`, a parameter and a `static` can.
* **Block scope.** A `let` is visible from the end of its own statement to the end
  of its enclosing block. Parameters are in the function's outermost block, which
  is also where the function body's top-level `let`s live. The body of an `if`, an
  `else` and a `for` is a new block. A `for` variable belongs to the **top scope
  of its own body block**, the same scope as that body's top-level `let`s; it is
  visible only inside that body and cannot be seen after the loop.
* **Two namespaces.** *Variables* (consts, statics, parameters, `let`s, `for`
  variables) and *functions* (`fn` declarations, and the built-ins)
  are looked up separately. A name followed by `(` is looked up among functions
  only; any other use of a name (as a value, as an assignment target) is looked up
  among variables only.
* **Shadowing is allowed across scopes, for variables.** A name declared in an
  inner block (a `let` or a `for` variable) hides a same-named outer local,
  parameter, `static` or `const` for the rest of the inner block, and does **not**
  change the outer one. After the inner block ends the outer name is visible again
  with its value untouched. So `let i: u8 = 99; for i: u8 in 0..3 { } return i;`
  returns 99, not 3; and
  `let c: u8 = 0; for i: u8 in 0..3 { for i: u8 in 0..4 { c = c + 1; } } return c;`
  returns 12 (3 outer iterations times 4 inner; the inner `i` hides the outer `i`,
  and `c` is the outer `let`).
* **A local cannot take the name of a function.** A `let`, a parameter or a `for`
  variable whose name is the name of any function (a user `fn`, or a built-in) is `nib.E12-duplicate-local`, even when the function is declared later
  in the file. Reason: calls resolve only among functions, so a local with a
  function's name could only mislead a reader. (Locals may still shadow a `const`
  or `static`.)
* **Redeclaration in the same scope is an error**: two `let`s of one name in one
  block, a `let` with the name of a parameter, two parameters with one name, and a
  `let` in a `for` body with the name of that `for` variable
  (`for i: u8 in 0..3 { let i: u8 = 9; }`) are `nib.E12-duplicate-local`.
* Using a name that is not in scope is `nib.E09-unknown-name`. That includes a
  function name used as a value (`return f;`) and as an assignment target
  (`f = 1;`): neither finds a variable. A `let` cannot refer to itself in its own
  initialiser (`let x: u8 = x;` refers to an outer `x` or is `nib.E09-unknown-name`).
* A call of a name that is not a function, including a `const` or `static`
  (`K()`), is `nib.E10-unknown-function`.
* **Globals are visible everywhere.** Every `const` and `static` is visible in the
  body of every function, whatever the order of declarations in the file. (A
  `const` initialiser still needs the consts it uses declared earlier, N9.)
* **Global namespace.** Every `fn`, `const` and `static` name lives in one global
  namespace. The built-ins occupy the global function namespace
  too. Two declarations of one name, of any kinds (two `fn`s, two `static`s,
  a `const` and a `static`, a `fn` and a `const`), are `nib.E11-duplicate-global`.
  Functions may be called before they are declared in the file.
* Assigning a value of a different type than the target's is
  `nib.E02-type-mismatch`.

### N8. `for` loops

`for i: T in lo .. hi { body }`

* `T` must be `u4`, `u8` or `bcd`. A `bool` loop variable is `nib.E19-for-var-type`
  (and then the bounds are not checked: `for i: bool in false..true { }` is one
  violation).
* `lo` and `hi` are typed `T` by the literal algorithm of N1 (a literal-only bound
  has expected type `T`; any other operand must already be `T`, else
  `nib.E02-type-mismatch`) and must be *constant expressions* (N1). A bound that
  mentions a parameter, `let`, `for` variable, `static` or call is `nib.E18-for-bound-nonconst`.
  Both bounds must be in range for `T`, so a `u4` loop cannot have `hi = 16`, and a
  `u8` loop cannot have `hi = 256`; the greatest iteration count is therefore 15
  (`u4`), 255 (`u8`) or 9 (`bcd`) when counting from 0.
* The range is **half-open**: the variable takes the values `lo, lo+1, ..., hi-1`,
  in that order, and the body runs once per value. The number of iterations is
  `hi - lo` when `hi > lo`, and **0 when `hi <= lo`** (an empty or reversed range
  is not an error and runs the body zero times).
* `hi` is evaluated once, before the first iteration. (Because bounds are constant,
  this is a property of the language, and an implementation may fold them.)
* The loop variable is a fresh variable in the body's top scope (N7), initialised
  to `lo` and given each next value at the start of each iteration. It is
  read-only. Because the variable is read-only and the bounds are constant, the
  trip count cannot depend on the body.
* A `return` inside the body leaves the function at once.

Cost of read-only loop variables and constant bounds: there is no way to leave a
loop early except `return` (`break` and `continue` are reserved words and refused,
N15). Cost of the half-open range with `hi` inside `T`: a loop cannot reach the top
value of its type (a `u4` loop stops at 14 at most, a `u8` loop at 254), so a test
that must visit every value, such as ING02 corpus row B5 "all 256 pairs", needs
care: it must test the top value outside the loop, or use a wider loop type.

### N9. Statics and constants

* A `const` or `static` initialiser must be a constant expression (N1) built from
  literals and `const`s declared *earlier in the file*. It may not name a `static`
  or call a function: `nib.E24-nonconst-init`. Any call in an initialiser is E24,
  whatever the callee: an unknown function (`nosuch()`) and `main()` are E24, not
  E10 or E22. A bare name that resolves to nothing is `nib.E09-unknown-name`. Its type must equal the declared
  type exactly (literals take the declared type, N1; a wrong type is
  `nib.E02-type-mismatch`, an out-of-range literal `nib.E01-literal-range`).
* All statics are initialised **before `main` starts**, in **declaration order**,
  each with the declared width (a `u4` static holds 0 to 15 at all times, a `bcd`
  static 0 to 9). Because initialisers are constant, the order is unobservable in
  v1; it is fixed so that a later version that relaxes the rule keeps a defined
  meaning. A static not yet reached by `main` still holds its initialiser value.
* A static keeps its value across calls and is shared by all functions. Nib has no
  static initialisation per call and no uninitialised storage.
* A `static` is the only data that survives a function return, and the only data
  other than the return value of `main` that a run can expose (N11).

### N10. Functions and calls

* A call `f(a1, ..., an)` must name a declared `fn` (else
  `nib.E10-unknown-function`; the only built-ins are the four conversions of N17
  and the three port operations of N18,
  so `print(x)` is an unknown function) and pass exactly as many arguments as `f`
  has parameters (else `nib.E07-arity`, for too few and for too many). Each
  argument must have *exactly* the declared parameter type, after literal typing
  (else `nib.E08-arg-type`). Arguments are passed by value.
* **Built-in conversions.** `lo`, `hi`, `widen` and `digit` are
  functions of the function namespace with the signatures of N17. They follow the
  call rules above (arity E07, argument type E08), they are *not* edges of the call
  graph, and a program may not declare a function with one of these names
  (`nib.E11-duplicate-global`).
* A function declared without `->` is *void*. Its call is a statement, never a
  value: using it as an operand, initialiser, argument or `return` value is
  `nib.E23-void-value`. Parentheses make a value, so a parenthesised void call
  used as a statement (`(g());`) is also E23. A call to a non-void function may
  also be used as a statement; its result is discarded.
* `return e;` in a function with return type `T` requires `e` of type exactly `T`
  (`nib.E05-return-type`). `return e;` in a void function is
  `nib.E05-return-type`. v1 has no bare `return;` (it is a syntax error,
  `nib.E26-syntax`, even in a void function); a void function finishes when its
  body ends.
* **Missing return.** In a function with a return type, *every* path from the entry
  to the end of the body must pass through a `return`, else
  `nib.E06-missing-return`. The rule is syntactic: a statement list *definitely
  returns* if one of its statements is a `return`, or is an `if` with an `else`
  where both blocks definitely return. A `for` loop never counts (its body might
  run zero times). So an `if/else` whose branches both return needs no further
  `return`; an `if` without `else` followed by nothing is `nib.E06-missing-return`.
* **Dead code is still checked.** Statements after a definite return are allowed
  (they never run), but they are scope-checked and type-checked like any other
  statement: a type error, an unknown name or an out-of-range literal in dead code
  is refused with its ordinary id, and a call in dead code is an edge of the call
  graph (next bullet).
* **Depth is computed only on an acyclic graph.** Any cycle is E15 and E16 is not
  reported (so `fn f() -> u8 { return f(); } fn main() -> u8 { return f(); }` is
  E15).
* **No recursion.** Build the static call graph over *all* functions in the
  program (an edge `A -> B` for each call of `B` in the body of `A`, whether or not
  the call is reachable at run time, dead code included). Any cycle, including a
  self-edge and including a cycle among functions never called from `main`, is
  `nib.E15-recursion`. (A call of `main` is never an edge: it is refused as E22
  first, so `main` is never in a cycle.)
* **Call depth.** `main` is at depth 0. A function called directly by `main` is at
  depth 1; a function called by a depth-1 function is at depth 2. The *call depth*
  of a program is the number of edges on the longest path in the call graph that
  starts at `main`. It must be **at most 2**. So `main -> f -> g` has depth 2 and
  is accepted; `main -> f -> g -> h` has depth 3 and is `nib.E16-call-depth`.
  (Rationale: the 4004 has a 3-entry hardware return stack; one entry is the
  harness's call into `main`, leaving two for nested calls, so three levels of
  callee would overflow.) Only functions reachable from `main` count toward depth.
  Functions not reachable from `main` are still fully checked by every other rule,
  and are not emitted.
* **Calls of `main`.** Any call of `main`, from any function including `main`
  itself, is `nib.E22-call-main`. (`return main();` inside `main` is E22, not E15.)
* The same function called from several places, or twice in one expression, is
  fine; depth is about the longest chain, not the number of calls.

### N11. Entry point and the result of a run

* A program must declare exactly one function named `main`; none is
  `nib.E20-no-main` (this covers the empty program), and two are
  `nib.E11-duplicate-global`.
* `main` takes no parameters and is `fn main()` or `fn main() -> T` for `T` one of
  `u4`, `u8`, `bcd`, `bool`; a parameter is `nib.E21-main-signature`.
* Running a program means: initialise the statics (N9), then run the body of `main`.
* **Observables.** The normative result of a run is the pair `(r, S)`:
  * `r`, the integer 0 to 255 that `main` returns: the value of the `return` for
    `-> u4`, `-> u8` and `-> bcd`; 0 or 1 for `-> bool`; and **0 for a void
    `main`** (it "returns" 0 to the harness); and
  * `S`, the **final value of every `static`**, as a map from static name to value,
    taken when `main` has returned. Consts are not observable (they cannot change).
  Two implementations agree on a program when they give the same `(r, S)`. A harness
  that can see only an exit code sees `r` (it is already within 0 to 255) and so can
  check only part of the result; effects of a void `main` are observable only
  through `S`, in an implementation that exposes it. Each worked example in this
  document states `r`, and states `S` when the program has statics.
* If a run does not finish within the reference interpreter's step budget (N16),
  there is no `(r, S)` and no verdict about the program (N16).

### N12. Targets and language limits

The rules above are the *language*. A target may refuse a program that is a valid
Nib program for a target-capacity reason; that refusal is not a language error, uses
the id namespace `target.<name>.*`, and must be reported with the id of the limit.

* **Static storage.** The language limit is **128 bytes = 256 nibbles** of statics,
  counted as `u4` 1 nibble, `u8` 2, `bcd` 1, `bool` 1. Exceeding it is
  `nib.E17-static-ram`. Reason: the 4004's general-purpose data RAM is the 256 main
  nibbles (4 banks x 4 registers x 16 characters). The 64 status characters are
  not general storage, so the earlier 160-byte figure counted memory the program
  cannot use, and is withdrawn. One number, 128 bytes, is used everywhere.
  Statics alone never exceed data RAM; the target refuses programs whose locals and
  temporaries do not fit (the language has no limit on locals below the
  guaranteed minimum of N16, and places none on temporaries).
* **Helper routines count against the stack.** A backend helper reached by a call
  (a software shift or comparison routine, or the code for a built-in conversion) occupies a hardware return-stack level while
  it runs, exactly as a Nib function does. A target must either inline such a
  helper, or refuse the program with its own `target.<name>.*` id (ING02 section
  4.4); it must not let a helper push the stack past its depth. The call depth of
  N10 counts Nib functions only, so a target's helpers are its own responsibility.
* **ROM.** The full 4004 holds 4096 bytes of program. Ingot-4 (ING02) defaults to
  256 bytes. A program that does not fit is the target refusal id of that backend,
  not a Nib language error.
* **Ingot-4 (decisions of record, ING02 section 11.2).** Statics live in registers
  and are refused as `statics-over-budget` when they do not fit; `bcd` arithmetic
  (`+` and `+?` producing a `bcd`) is refused as `bcd-arith-unspecified` because
  `DAA` is outside its opcodes. N3 still defines what `bcd` `+` and `+?` *mean*; the
  refusal is a limit of that target, so the reference interpreter and every target
  that supports `bcd` must follow N3, and Ingot-4 must refuse rather than guess.

### N13. Not in v1; reserved for a later version

`while`, `*`, `/` and `%` are not in v1 (D3). The implementation must refuse them
with `nib.E25-not-in-v1`. The grammar file `code/grammars/nib/nib.grammar` must
not contain `while_stmt` or `mul_expr`.

**The E25 list is closed.** `nib.E25-not-in-v1` is reported for exactly these three
things and nothing else:

1. the keyword `while` at the start of a statement (the previous token is `{`, `;`
   or `}`, at brace depth 1 or more; the rule is applied to the token stream, so it
   does not depend on the braces belonging to a `fn`);
2. any `STAR`, `SLASH` or `PERCENT` token anywhere in the source outside comments;
3. the token `let`, then the name `mut`, then another name (`let mut n ...`).

E25 is decided on the token stream, so it wins over a *syntax* error (`return 2 *;`
is E25). A *lexical* error, anything the lexer cannot turn into a token (a stray
character, a bad byte), is E26 and wins over E25: `return 2 * $;` and
`let s: u8 = "a*b";` are E26. Everything else that is not valid Nib is
`nib.E26-syntax`. In particular `while` anywhere else (`let while: u8 = 1;`) is E26
because `while` stays a reserved word (N15), and `let mut: u8 = 1;` is *valid* (`mut`
is not reserved). The `print` of NIB04 is not a Nib construct (an unknown
function, `nib.E10-unknown-function`).

**There are no block comments.** `nib.tokens` defines only line comments (N15), so
`/* note */` lexes as `SLASH STAR NAME STAR SLASH` and is `nib.E25-not-in-v1` by
rule 2; there is no "unterminated block comment" error. `*`, `/` and `%` must be
recognised by the lexer as tokens so that E25 is reported rather than a character
error.

**Reserved rule for any later version that adds `/` and `%` (D1).** Unsigned, per
type with width N: `x / 0` is all ones of the width (`15` for `u4`, `255` for
`u8`), and `x % 0` is `x`. Division by zero never traps, never refuses and never
panics. (A later version that adds `*` would define it as the low N bits of the
product, consistent with D2.) This paragraph states no v1 behaviour, and no v1
test may depend on it.

### N14. Assurance targets

* **Reference interpreter (D4).** A Rust interpreter over the *typed* Nib AST that
  implements this section directly, with no code shared with any compiler or the
  IIR. It is the oracle every backend column is compared with. Until a compiler
  agrees with it on a program, the claim "Nib program P runs correctly on backend X"
  is not made.
* **Conformance corpus.** Every row of the refusal catalogue is one negative test
  (the id must match, and the failure must be a clean error, never a panic), and
  every worked-value table above and every test program of N5, N6, N7 is a
  positive test, compared on `(r, S)`. These give the *tested* rung.
* **Operator kernel.** For `u4` there are 256 operand pairs and for `u8` 65,536.
  The u4 and u8 operator kernel (`+`, `-`, `+%`, `+?`, `&`, `|`, `^`, `~`, shifts and
  the six comparisons) is small enough to enumerate over every pair against the
  interpreter, and to model in Warrant. Such a claim would be reported as
  `exhaustive` (rung 2) only if its report states the full domain, which VER31 does
  not yet allow, so until then it is reported as *tested*, with the case count.
  (The conversions `lo`, `hi`, `widen`, `digit` join the kernel:
  256 `u8` inputs for `lo` and `hi`, 16 for `widen`, 10 for `digit`.)
  This section makes no claim above *tested*.

### N15. Lexical rules and source text

**`code/grammars/nib/nib.tokens` is normative** for the token set, the
first-match-wins order, the keyword list and the skip patterns. If this document's
prose and `nib.tokens` disagree about what a token is, `nib.tokens` wins, with one
carve-out: the keyword list is `nib.tokens` plus `u4 u8 bcd bool break continue`;
for these six this document wins until `nib.tokens` is updated (tracked in
#21486). The
comments in that file (for example its "160 bytes" and its description of `while`
and of the 4004's logical instructions) are not normative and are stale (see
"Companion documents").

* **Source** is a byte sequence that must be valid UTF-8; anything else is
  `nib.E26-syntax`.
* **Whitespace** is space, tab, carriage return, newline (`WHITESPACE`). Any other
  control character, a form feed, a NUL or a byte-order mark is a stray character.
  **A BOM (U+FEFF) is `nib.E26-syntax`**, at the start of the file or anywhere; it is
  not stripped.
* **Comments**: only `//` to the end of the line (`LINE_COMMENT`). `//` always starts
  a comment. There are no block comments (N13).
* **Non-ASCII is allowed only inside comments.** Outside a comment every byte must
  be ASCII; a non-ASCII character in or outside an identifier (`let é: u8 = 1;`) is
  `nib.E26-syntax`. Identifiers match `[a-zA-Z_][a-zA-Z0-9_]*`.
* **Bidirectional and invisible format characters are refused everywhere**, even
  inside comments: U+200E, U+200F, U+202A to U+202E and U+2066 to U+2069 are
  `nib.E26-syntax`. Otherwise a comment could make the source a reviewer sees differ
  from what the compiler parses (the "Trojan Source" class, CVE-2021-42574).
* **Comments contain no control characters and no other line breaks.** Inside a
  `//` comment every byte other than horizontal tab (U+0009) must be printable: a
  C0 control (U+0000 to U+001F except tab, which includes a carriage return not
  followed by a line feed), DEL (U+007F), and the line breaks U+0085, U+2028 and
  U+2029 are `nib.E26-syntax`. A line ends only at LF, optionally preceded by CR.
  Otherwise an editor that breaks lines at a lone CR would show code that the
  compiler treats as comment text. This narrows `nib.tokens`'s `//[^\n]*`, and this
  document wins until `nib.tokens` is updated (#21486).
* **Decimal literals** `[0-9]+`; leading zeros are allowed and mean nothing special
  (`007` is 7; there is no octal). **Hex literals** are `0x` followed by one or more
  hex digits, where the `x` is **lowercase only** and the digits are either case
  (`0xAb`). `0X1F` is `INT_LIT` 0 then `NAME` `X1F`, which is `nib.E26-syntax`;
  `0x` alone is `INT_LIT` 0 then `NAME` `x`, also E26. There are no digit
  separators and no floating-point literals (`1.5` is `1` then a stray `.`,
  E26, because only `..` is a token).
* **Keywords** (reserved words, always `nib.E26-syntax` as a name, case-sensitive):
  `fn let static const return for while in if else true false`, as in
  `nib.tokens`. `while` stays reserved although it is not a construct (N13), so
  `let while: u8 = 1;` is E26.
* **Also reserved in v1** (mandatory now; `nib.tokens` is left unchanged in this
  revision and gains them later, #21486): the four type names `u4 u8 bcd bool`, and `break` and `continue`.
  Using any of them as a variable or function name is `nib.E26-syntax` (so
  `let u8: u8 = 1;` and `break;` are E26, not an unknown-name error). They are
  reserved so that a type or a missing construct can never be mistaken for a name.
* The names of the built-ins `lo hi widen digit` are *not*
  reserved words; they are names in the function namespace (N7, N10), so
  `fn lo()` is E11 and `let lo: u8 = 1;` is E12.
* The first-match-wins order of `nib.tokens` makes `+%` and `+?` single tokens
  before `+`, and `..` before any single dot.

### N16. Implementation limits, and the reference interpreter's fuel

A language with constant bounds always terminates, but some programs are too large
or run too long to check. v1 therefore has one refusal for size and one verdict for
length. A compiler never runs a program's statements or loop bodies while compiling:
only constant expressions (literals, consts, bounds) are evaluated, so compile time
is bounded by source size whatever the program would do when run.

**`nib.E27-limit` (implementation limit).** An implementation may refuse a
program that exceeds a documented limit of its own, with this id and without
panicking, overflowing its stack or running out of memory. It must accept every
program that stays within these **guaranteed minimums**, and must document its
actual limits. **Only the quantities in this table may be limited**; no other
size or count may cause E27.

| Quantity | Guaranteed minimum |
|----------|--------------------|
| Syntactic nesting depth (enclosing blocks, parentheses, prefix operators and call argument lists, counted together) | at least 64 |
| Operators in one expression (a left-associative chain of 1024 operators must not need 1024 stack frames) | at least 1024 |
| Functions in a program | at least 256 |
| Statics, and consts, each | at least 256 (so 256 `u4` statics, exactly the 128-byte limit, is expressible) |
| Locals in one function (parameters, `let`s and `for` variables together) | at least 64 |
| Statements in one block | at least 1024 |
| Identifier length | at least 64 characters |
| Source size | at least 1 MiB |
| Digits in one literal | not limited separately: a literal too large for every type is always `nib.E01` (N1); source size bounds its length |

(The earlier Rust frontend's parser refuses beyond a nesting of 200; that is within
the rule, since 200 is at least 64.) A test for E27 cannot name one input that
every implementation refuses, so its test is: a program past the documented limit
(for example `return` followed by 1,000,000 `(`, `0`, and 1,000,000 `)`) must end
in either its correct `(r, S)` or `nib.E27-limit`, and in nothing else.

**Fuel.** The reference interpreter (N14) counts *steps*: one step for each
statement started (a loop iteration counts the loop statement's test as one) and one
for each expression node evaluated. It stops with the harness verdict
**"not finished"** when the count passes its *step budget*, which defaults to
10^9 steps and may be set by the caller. "Not finished" is **not** a language error,
is not an id of the catalogue, and is not a result: it says only that this harness
did not run the program to its end, and no claim is made about the program. (A valid
v1 program always terminates in principle, but may take longer than any budget:
five nested `for i: u8 in 0..255` loops run about 255^5, roughly 10^12, iterations.)
The granularity of step counting is implementation-defined (the figure above is a
guide, not an exact count), so no test may sit within a factor of 10 of the budget.
Every program of the conformance corpus must finish within 10^7 steps. A
conformance test of the verdict is the following program, which must give "not
finished" at the default budget and must never give a result or an id:

```nib
static n: u8 = 0;
fn main() -> u8 {
    for a: u8 in 0..255 { for b: u8 in 0..255 { for c: u8 in 0..255 {
        for d: u8 in 0..255 { for e: u8 in 0..255 { n = n +% 1; } } } } }
    return n;
}
```

### N17. Conversion built-ins and mixed precedence (normative; accepted 2026-12-14 by the owner)

Two language changes were proposed in revision 0.2.1 and **accepted by the owner on
2026-12-14**. This section is normative and is the complete statement of both; N1,
N6, N7, N10 and the refusal catalogue carry the same rules in their own places.

#### 14a: conversion built-ins (accepted)

Four built-in functions, the only conversions in v1. They are *total* (defined for
every value of their parameter type), called like functions, and not user-definable:
the built-ins occupy the global function namespace, so a `const`, `static` or `fn`
with one of these names is `nib.E11-duplicate-global`, a local (a `let`, a parameter
or a `for` variable) with one of these names is `nib.E12-duplicate-local`, and the
name used as a value is E09 (N7). Cost: `lo`, `hi` and `digit` are common names that
existing programs use (ING02 line 100 has `static digit`, and Example 1 of the 0.2.0
text had a local `digit`), and each such program must be renamed. A call to a
built-in is a function call, so it is never a constant expression (N1, N9), however
total and pure the built-in is: `const K: u4 = lo(0xAB);` is
`nib.E24-nonconst-init` and `for i: u4 in 0..lo(1) { }` is
`nib.E18-for-bound-nonconst`. They are not call-graph edges (N10) and do not count toward call depth; a
target that needs a helper routine for one must inline it or refuse (N12).

| Built-in | Signature | Value | Worked values |
|----------|-----------|-------|---------------|
| `lo(x)` | `u8 -> u4` | the low nibble, `x mod 16` | `lo(0xAB)` = 11, `lo(255)` = 15, `lo(16)` = 0 |
| `hi(x)` | `u8 -> u4` | the high nibble, `floor(x / 16)` | `hi(0xAB)` = 10, `hi(255)` = 15, `hi(15)` = 0, `hi(16)` = 1 |
| `widen(x)` | `u4 -> u8` | the same integer | `widen(15)` = 15, `widen(0)` = 0 |
| `digit(x)` | `bcd -> u4` | the same integer (0 to 9) | `digit(9)` = 9, `digit(0)` = 0 |

There is deliberately no `u4 -> bcd` or `u8 -> bcd` (partial: 10 to 15 would have no
value) and no `bool` conversion. A literal argument takes the parameter type by N1
(`lo(0xAB)` is `lo` of the `u8` 171).

Refusal ids for misuse (each row is a test, using the same ids as any call, N10):

| Misuse | Id | Example |
|--------|----|---------|
| wrong number of arguments | `nib.E07-arity` | `let a: u4 = lo(); return 0;` ; also `let a: u4 = hi(); return 0;`, `let a: u8 = widen(); return 0;`, `let a: u4 = digit(); return 0;` |
| wrong argument type | `nib.E08-arg-type` | `let x: u4 = 1; let a: u4 = lo(x); return 0;`; `let x: u4 = 1; let a: u4 = hi(x); return 0;`; `let x: u8 = 1; let a: u8 = widen(x); return 0;`; `let x: u4 = 1; let a: u4 = digit(x); return 0;` |
| literal out of range for the parameter | `nib.E01-literal-range` | `let a: u4 = lo(300); return 0;`; `let a: u4 = digit(10); return 0;` |
| result used at the wrong type | `nib.E02-type-mismatch` | `let a: u8 = lo(1); return 0;` (initialiser: `lo` gives `u4`) |
| declaring a function of that name | `nib.E11-duplicate-global` | `fn lo() { } fn main() -> u8 { return 0; }` |
| declaring a `const` or `static` of that name | `nib.E11-duplicate-global` | `const hi: u8 = 1; fn main() -> u8 { return 0; }`; `static digit: u8 = 0; fn main() -> u8 { return 0; }` |
| a local of that name | `nib.E12-duplicate-local` | `let hi: u8 = 1; return 0;` |
| the name used as a value | `nib.E09-unknown-name` | `return widen;` |

Why: the 0.2.0 text had no way to turn a `u8` into a `u4`, so nibble-extraction code
could only return `u8` values in 0 to 15, which loses the type information that
Ingot-4 and the 4004 backend need.

#### 14b: mixed precedence refused (accepted)

Mixing the bitwise level (`&`, `|`, `^`), the shift level and the additive level
without parentheses is refused with a new id, `nib.E28-mixed-precedence`. The exact
rule is in N6: an operator of one of those three levels that is a direct,
unparenthesised operand of an operator of a different one of the three. Within one
level, operators stay left-associative and are accepted (`a & b | c`,
`a + b - c`, `a << 1 << 2`). Why: Nib's bitwise operators bind tighter than `+`,
unlike C, so `a + b & c` means `a + (b & c)`, which most readers will misread. A
refusal costs a pair of parentheses and removes the trap. Cost: every mixed
expression needs explicit parentheses.

### N18. Port I/O built-ins (normative; accepted 2026-12-25 by the owner, #22963)

The MCS-4 family talks to the outside world through 4-bit ports: the I/O lines of a
ROM chip (read with `RDR`, written with `WRR`) and the output lines of a RAM chip
(written with `WMP`; they cannot be read). Three built-in functions reach them.

| Built-in | Signature | Effect | 4004 instruction |
|----------|-----------|--------|------------------|
| `port_read(P)` | `(selector) -> u4` | reads ROM port `P` and returns the value | `RDR` |
| `port_write(P, v)` | `(selector, u4)`, void | writes `v` to ROM port `P` | `WRR` |
| `ram_port_write(P, v)` | `(selector, u4)`, void | writes `v` to RAM output port `P` | `WMP` |

#### The selector

`P` names a port. It is **not** a run-time value: it must be an integer literal,
decimal or hexadecimal, optionally parenthesised. A name (even a `const`), an
operator, or a call in that position is `nib.E29-port-selector`, and so is a literal
out of range:

| Built-in | Range of `P` | Why |
|----------|--------------|-----|
| `port_read`, `port_write` | 0 to 15 | `SRC` carries a 4-bit ROM chip number |
| `ram_port_write` | 0 to 3 | the four RAM chips of RAM bank 0. Banks 1 to 3 are not offered because the 4004 `DCL` bank encoding is not settled between the oracles (ING04 finding F5) |

The 4004 selects a port by putting an address in a register pair (`SRC`), so the
number has to be known when the code is generated. A later revision may admit
`const` names; no program that is valid today would change meaning.

#### Names, types and calls

The three names are in the function namespace exactly like the N17 built-ins: a
`fn`, `const` or `static` of that name is `nib.E11-duplicate-global`, a local is
`nib.E12-duplicate-local`, and the name used as a value is `nib.E09-unknown-name`.
They are not call-graph edges (N10). Arity is `nib.E07-arity` (1 for `port_read`,
2 for the writes), checked before the selector. The value `v` must have type `u4`
exactly (`nib.E08-arg-type`; a literal takes type `u4` by N1, so `16` is
`nib.E01-literal-range`). A `u8` is narrowed with `lo` or `hi`, a `bcd` digit with
`digit`. `port_write` and `ram_port_write` are void, so using one as a value is
`nib.E23-void-value`. `port_read(P);` as a statement is allowed: the port is read
and the value is discarded. A port operation is a call, so it is never a constant
expression (`nib.E24-nonconst-init`, `nib.E18-for-bound-nonconst`).

#### Effects and order

A port operation is an **effect**. Each time control reaches it, it happens exactly
once, in program order (N6: left to right; the value `v` is fully evaluated first).
An implementation must not fold, merge, duplicate, remove, reorder or hoist port
operations. Two writes of the same value to the same port are two writes. A
`port_read` whose value is unused still reads. A `port_read` inside a loop reads
once per iteration, even though its selector is constant.

#### What a run observes

The result of a run (N11) becomes `(r, S, P)`, where `P` is the ordered list of
port events: *(write ROM, port, value)*, *(write RAM, port, value)* and *(read,
port, value returned)*. What a read returns is decided by the environment. The v1
oracles (the reference interpreter, the IIR VM and `intel4004-simulator`) use the
**loop-back** environment: a ROM port read returns the value last written to that
port, and 0 before any write. `intel4004-simulator` models a single ROM port and
one output port per RAM bank and does not decode the chip number, so it agrees
with this model only for programs that use one ROM port number and one RAM port
number. An input pin that the program did not drive (a button) cannot be modelled
until the system simulator of #22964 exists.

#### Targets

| Target | Behaviour |
|--------|-----------|
| `intel4004` (`lang-aot --emit=intel4004`) | emits `SRC` plus `RDR` / `WRR` / `WMP` (lowering below) |
| `vm` (`vm-core`, and the JIT through its interpreter) | loop-back port latches, no hardware |
| reference interpreter (`nib-semantics`) | loop-back model; records `P` |
| `ingot4` (PF46, 21 opcodes, **no I/O instruction**) | refused: `target.ingot4.no-ports` |
| every other IIR target (native, LLVM, WASM, JVM, CLR, BEAM, RISC-V, ARM, 8008, ...) | refused: `target.<name>.no-ports` |
| Route A compiler IR (`nib-compiler`, `nib-wasm-compiler`, `nib-jvm-compiler`, `nib-clr-compiler`) | refused: `target.route-a.no-ports` (frozen lane, LANG106: no new operations) |

A refusal is a compile-time error that names the target and the reason. It is never
a silent substitute, such as printing the value.

The current `intel4004` code generator compiles **straight-line programs only**: no
`for`, `if`, comparison or call, and of the arithmetic operators only `u4`
addition (a limit that predates ports and is tracked by #21446). A port program that uses one of those is refused by the code generator.
For a port program the generated `main` ends in a jump to itself, so the chip halts
and the effects happen once; only `main` is emitted.

#### IIR form

No new IIR operation. The built-ins use the two I/O operations of LANG01:

```text
port_read(p)          io_in   dest, [p]            type_hint "u4"
port_write(p, v)      io_out  [p, v]               type_hint "u4"
ram_port_write(p, v)  io_out  [16 + p, v]          type_hint "u4"
```

`p` is an immediate integer operand. In the MCS-4 port numbering used here, IIR
ports 0 to 15 are the ROM ports and 16 to 19 are RAM output ports 0 to 3. A
two-operand `io_out` is a port write; it is not the one-operand print form that
`iir-builtin-lowering` produces (#22959), and a backend that only implements print
must refuse it.

#### 4004 lowering

`P0` (registers `R0`, `R1`) is reserved for addresses. `v` is in register `Rv`.

```text
port_write(p, v)      FIM P0, p<<4 ; SRC P0 ; LD Rv ; WRR
port_read(p)          FIM P0, p<<4 ; SRC P0 ; RDR              (result in ACC)
ram_port_write(p, v)  LDM 0 ; DCL ; FIM P0, p<<6 ; SRC P0 ; LD Rv ; WMP
```

(`LD Rv` is omitted when the value is already in the accumulator.)

#### Worked example

```nib
fn main() {
    let count: u4 = 0;
    port_write(0, count);
    count = count +% 1;
    ram_port_write(1, count);
    port_write(0, port_read(0) +% count);
}
```

`r` = 0, `S` is empty, and with the loop-back environment `P` is:

1. write ROM port 0, value 0
2. write RAM port 1, value 1
3. read ROM port 0, value 0
4. write ROM port 0, value 1

The read is evaluated before `count` is read (left to right), and happens once.

---

## Refusal catalogue

Every row is a compile error. A conforming implementation, given the example,
**must** refuse it with the id shown (the id is what tests match; message wording
is free), must do so without panicking, and must refuse at compile time (not at
link or run time). The rule column points at the section that defines the rule.
Every example is the specification of one negative conformance test; a rule with
no row here has no refusal. The one exception is `nib.E27-limit`, whose test is
stated in its row.

Example convention: a program starting with `fn`, `static` or `const` is complete.
Any other example is the body of `fn main() -> u8 { BODY }`, and ends in its own
`return`. **Every example breaks exactly one rule and gives exactly one id**; the
first example of each row is its canonical one. Which id is reported for a program
that breaks several rules is unspecified, so tests use single-violation programs.
Which id a single violation gets is decided by the id precedence of N1. The built-in and E28 rows are the N17 decisions (14a, 14b); E29 and the
port built-ins are N18.

| Id | Rule | Single-violation example programs |
|----|------|-----------------------------------|
| `nib.E01-literal-range` | A literal token does not fit its type (N1). | `let a: u8 = 300; return 0;`; also `let a: u4 = 16; return 0;`, `let d: bcd = 10; return 0;`, `if 256 > 255 { return 1; } return 0;`, `for i: u8 in 0..256 { } return 0;`, `return 300;`, `let x: u4 = 0; if x == 16 { return 1; } return 0;` (sibling typing), `let x: u4 = 1; let y: u4 = x << 16; return 0;`, `let a: u4 = 16 + 0; return 0;`, `let a: u8 = 99999999999999999999999; return 0;` |
| `nib.E02-type-mismatch` | An initialiser, assignment, `for` bound, or operand pair has the wrong type, or a number is used as `bool` in one of those positions (N1, N2, N5, N7, N8, N9). | `let a: u4 = 1; let b: u8 = 2; let c: u8 = a + b; return 0;` (operand pair); also `let b: bool = 1; return 0;` (initialiser), `let a: u8 = 1; a = true; return 0;` (assignment), `const K: u8 = true; fn main() -> u8 { return 0; }` (const initialiser), `static s: bool = 1; fn main() -> u8 { return 0; }` (static initialiser), `let u: u8 = 1; let w: u4 = u; return 0;`, `fn f(a: u4, b: u8) -> bool { return a < b; } fn main() -> u8 { return 0; }`, `let a: u8 = 1; let b: bool = a == true; return 0;`, `for i: u8 in 0..true { } return 0;` (`for` bound), `let t: bool = true; if t == 1 { return 1; } return 0;` (`bool` sibling under `==`) |
| `nib.E03-operator-type` | An operator is not defined for its operand type: `-`, `+%`, `&`, `\|`, `^`, `~`, shifts on `bcd`; any arithmetic or bitwise on `bool`; `!`, `&&`, `\|\|` on a number; `<` on `bool` (N3, N4, N5). | `let a: bcd = 5; let b: bcd = a - 1; return 0;`; also `let a: bcd = 5; let b: bcd = a +% 1; return 0;`, `let a: bcd = 5; let b: bcd = a & 1; return 0;`, `let a: bcd = 5; let b: bcd = a << 1; return 0;` (shift on `bcd`), `let a: bcd = 5; let b: bcd = ~a; return 0;`, `let x: u8 = 1; let b: bool = !x; return 0;`, `let b: bool = !5; return 0;`, `let t: bool = true; let u: bool = t & t; return 0;`, `let a: u8 = 1; let b: u8 = 2; let c: bool = a && b; return 0;` (`int && int`), `if 1 && true { return 1; } return 0;`, `let t: bool = true; let u: bool = t < t; return 0;` (`<` on `bool`), `let t: bool = true; let u: u8 = t + 1; return 0;` (no E02 follows), `let a: u8 = 1; let b: u8 = 2; let c: u8 = 3; let d: bool = a < b < c; return 0;` |
| `nib.E04-condition-not-bool` | An `if` condition is not `bool` (N5). | `if 5 { return 1; } return 0;`; also `let x: u8 = 1; if x { return 1; } return 0;`, `if 1 + 1 { return 1; } return 0;` |
| `nib.E05-return-type` | `return` value has the wrong type, or a value is returned from a void function (N10). | `fn f() -> bool { return 1; } fn main() -> u8 { return 0; }`; also `fn f(x: u8) -> u4 { return x; } fn main() -> u8 { return 0; }`, `fn f() { return 3; } fn main() -> u8 { return 0; }`, `fn f() -> u8 { return true; } fn main() -> u8 { return 0; }` |
| `nib.E06-missing-return` | A non-void function has a path with no `return` (N10). | `fn main() -> u8 { }`; also `fn f(a: u8) -> u8 { if a > 1 { return 1; } } fn main() -> u8 { return f(2); }`, `fn f() -> u8 { for i: u8 in 0..3 { return 1; } } fn main() -> u8 { return 0; }` |
| `nib.E07-arity` | A call passes too few or too many arguments (N10). | `fn f(a: u8, b: u8) -> u8 { return a; } fn main() -> u8 { return f(1); }`; also `fn f(a: u8) -> u8 { return a; } fn main() -> u8 { return f(1, 2); }`; built-ins: `let a: u4 = lo(); return 0;` |
| `nib.E08-arg-type` | An argument's type is not the parameter's type exactly, including a number where a `bool` parameter is declared (N1, N10). | `fn f(a: u4) -> u4 { return a; } fn main() -> u8 { let x: u8 = 1; let y: u4 = f(x); return 0; }`; also `fn f(a: bool) -> bool { return a; } fn main() -> u8 { let b: bool = f(1); return 0; }`; built-ins: `let x: u4 = 1; let a: u4 = lo(x); return 0;`, `let x: u8 = 1; let a: u8 = widen(x); return 0;`, `let x: u4 = 1; let a: u4 = digit(x); return 0;` |
| `nib.E09-unknown-name` | A name is not a variable in scope, including a function used as a value or assignment target (N7). | `return y;`; also `x = 1; return 0;`, `let x: u8 = x; return 0;`, `fn f() -> u8 { return 1; } fn main() -> u8 { return f; }`, `fn f() -> u8 { return 1; } fn main() -> u8 { f = 1; return 0; }`; built-ins: `return widen;` |
| `nib.E10-unknown-function` | A call names no function; includes `print`, and calling a `const` or `static` (N7, N10, N13). | `return g();`; also `print(1); return 0;`, `const K: u8 = 1; fn main() -> u8 { return K(); }`, `static s: u8 = 1; fn main() -> u8 { return s(); }` |
| `nib.E11-duplicate-global` | Two `fn`, `const`, `static` declarations share a name, or two `main` (N7, N11). | `fn f() { } fn f() { } fn main() -> u8 { return 0; }`; also `const A: u8 = 1; static A: u8 = 2; fn main() -> u8 { return 0; }`, `static s: u8 = 1; static s: u8 = 2; fn main() -> u8 { return 0; }` (static against static), `fn f() { } const f: u8 = 1; fn main() -> u8 { return 0; }`, `fn main() -> u8 { return 0; } fn main() -> u8 { return 1; }`; built-ins: `fn lo() { } fn main() -> u8 { return 0; }`, `const hi: u8 = 1; fn main() -> u8 { return 0; }`, `static digit: u8 = 0; fn main() -> u8 { return 0; }` |
| `nib.E12-duplicate-local` | The same name twice in one scope (parameters, and a `for` variable in its body's top scope, included), or a local named as a function (N7). | `let a: u8 = 1; let a: u8 = 2; return 0;`; also `fn f(a: u8, a: u8) -> u8 { return a; } fn main() -> u8 { return 0; }`, `fn f(a: u8) -> u8 { let a: u8 = 1; return a; } fn main() -> u8 { return 0; }`, `for i: u8 in 0..3 { let i: u8 = 9; } return 0;`, `fn f() -> u8 { return 1; } fn main() -> u8 { let f: u8 = 2; return 0; }`, `fn g() -> u8 { return 1; } fn f(g: u8) -> u8 { return g; } fn main() -> u8 { return 0; }`; built-ins: `let hi: u8 = 1; return 0;` |
| `nib.E13-assign-const` | Assignment to a `const` (N7). | `const K: u8 = 1; fn main() -> u8 { K = 2; return 0; }` |
| `nib.E14-assign-loop-var` | Assignment to a `for` variable (N7). | `for i: u8 in 0..3 { i = 1; } return 0;` |
| `nib.E15-recursion` | The call graph has a cycle (N10). | `fn f(n: u8) -> u8 { return f(n - 1); } fn main() -> u8 { return 0; }`; also `fn a() -> u8 { return b(); } fn b() -> u8 { return a(); } fn main() -> u8 { return 0; }` (a cycle among functions `main` never calls), `fn f() -> u8 { return f(); } fn main() -> u8 { return f(); }` (a cycle on a path from `main`: E15, E16 is not reported). A call of `main` is never E15; it is E22. |
| `nib.E16-call-depth` | Longest call path from `main` has more than 2 edges (N10). | `fn d() -> u8 { return 1; } fn c() -> u8 { return d(); } fn b() -> u8 { return c(); } fn main() -> u8 { return b(); }` (depth 3). The accepted boundary: `fn c() -> u8 { return 1; } fn b() -> u8 { return c(); } fn main() -> u8 { return b(); }` (depth 2) |
| `nib.E17-static-ram` | Statics total more than 256 nibbles (128 bytes) (N12). | 129 statics of `u8` (258 nibbles), `static s0: u8 = 0;` through `static s128: u8 = 0;`, plus `fn main() -> u8 { return 0; }`. The accepted boundary: exactly 128 `u8` statics (256 nibbles), or exactly 256 `u4` statics |
| `nib.E18-for-bound-nonconst` | A `for` bound is not a constant expression (N8). | `let n: u8 = 3; for i: u8 in 0..n { } return 0;`; also `static s: u8 = 3; fn main() -> u8 { for i: u8 in 0..s { } return 0; }`, `fn f(n: u8) -> u8 { for i: u8 in 0..n { } return 0; } fn main() -> u8 { return 0; }`, `fn g() -> u8 { return 3; } fn main() -> u8 { for i: u8 in 0..g() { } return 0; }`, `for i: u8 in 0..3 { for j: u8 in 0..i { } } return 0;` (a `for` variable), `for i: u4 in 0..lo(1) { } return 0;` (a built-in call, N17) |
| `nib.E19-for-var-type` | A `for` variable has type `bool` (N8). | `for i: bool in false..true { } return 0;` |
| `nib.E20-no-main` | The program has no `main` (N11). | `fn answer() -> u8 { return 42; }`; also the empty program |
| `nib.E21-main-signature` | `main` has parameters (N11). | `fn main(x: u8) -> u8 { return x; }` |
| `nib.E22-call-main` | Any call of `main`, from any function including `main` itself (N10). | `fn main() -> u8 { return main(); }`; also `fn f() -> u8 { return main(); } fn main() -> u8 { return 0; }`, `fn main() { main(); }` |
| `nib.E23-void-value` | A void call is used as a value, in any position (N1, N10). | `fn g() { } fn main() -> u8 { let x: u8 = g(); return x; }`; also `fn g() { } fn h(a: u8) -> u8 { return a; } fn main() -> u8 { return h(g()); }` (E23, not E08), `fn g() { } fn f() -> u8 { return g(); } fn main() -> u8 { return 0; }` (E23, not E05), `fn g() { } fn main() -> u8 { let x: u8 = g() + 1; return x; }` (E23; the literal is not reported), `fn g() { } fn main() -> u8 { (g()); return 0; }` (a parenthesised void call) |
| `nib.E24-nonconst-init` | A `const` or `static` initialiser is not a constant expression (N9). | `fn f() -> u8 { return 1; } static a: u8 = f(); fn main() -> u8 { return 0; }`; also `static a: u8 = nosuch(); fn main() -> u8 { return 0; }` (an unknown callee is still E24), `static a: u8 = main(); fn main() -> u8 { return 0; }` (E24, not E22), `static a: u8 = 1; static b: u8 = a; fn main() -> u8 { return 0; }`, `const K: u8 = L; const L: u8 = 1; fn main() -> u8 { return 0; }`, `const K: u4 = lo(0xAB); fn main() -> u8 { return 0; }` (a built-in call, N17) |
| `nib.E25-not-in-v1` | Exactly one of: `while` at the start of a statement; any `*`, `/` or `%` token; `let mut` followed by a name (N13). Nothing else is E25. | `let n: u8 = 0; while n < 3 { n = n + 1; } return n;`; also `return 2 * 3;`, `return 6 / 2;`, `return 6 % 4;`, `let mut n: u8 = 0; return n;`, `/* note */ return 0;` (no block comments: `/` then `*`), `return 2 *;` |
| `nib.E26-syntax` | Every other lexical or syntax error (N15), never a panic. | `let a: u8 = 1 return a;`; also `return $;` (also `#`, `@`, `"`, `[`), `let s: u8 = "hi"; return 0;`, `return -1;` (no unary minus), a source that begins with U+FEFF (BOM), a NUL or other control byte, `let é: u8 = 1; return 0;` (non-ASCII outside a comment), `return 0X1F;` (uppercase `X`), `return 2 * $;` (a lexical error beats E25), `let s: u8 = "a*b"; return 0;`, `return 1.5;`, `let x = 1; return 0;` (no type), `let a: x = 1; return 0;` (bad type name), `let a: u8[4] = 1; return 0;` (array type), `fn f() -> u8 { return; } fn main() -> u8 { return 0; }` (`return;` in a non-void function), `let a: bool = true; if a { } else if a { } return 0;` (no `else if`), `let a: u8 = 0; a += 1; return a;`, `let a: u8 = 0; return a[0];`, `for i: u8 in 0..3 { break; } return 0;` (reserved word), `let while: u8 = 1; return 0;` (reserved word; not E25), `let u8: u8 = 1; return 0;` (reserved word) |
| `nib.E27-limit` | The program exceeds an implementation's documented limit, which is never below the guaranteed minimums of N16. Optional: an implementation may accept instead. | Test: `return`, then 1,000,000 `(`, then `0`, then 1,000,000 `)`, then `;`. The result must be the correct `(r, S)` or `nib.E27-limit`, and never a crash or a hang. Programs at or below the minimums must be accepted. |
| `nib.E28-mixed-precedence` | An operator of the additive, shift or bitwise level is a direct, unparenthesised operand of an operator of another of those levels (N6). | `let a: u8 = 1; let b: u8 = 2; let c: u8 = 3; let d: u8 = a + b & c; return 0;`; also `let a: u8 = 1; let b: u8 = 2; let c: u8 = 3; let d: u8 = a & b + c; return 0;`, `let a: u8 = 1; let b: u8 = 2; let d: u8 = a << 1 + b; return 0;`, `let a: u8 = 1; let b: u8 = 2; let d: u8 = a & b << 1; return 0;`. Accepted: `(a + b) & c`, `a + (b & c)`, `a + b - c`, `a & b \| c`, `a << 1 << 2`, `~a & b`. |
| `nib.E29-port-selector` | The selector of a port built-in is not an integer literal, or is out of range (N18). | `port_write(16, 1); return 0;`; also `let x: u4 = port_read(16); return 0;`, `ram_port_write(4, 1); return 0;`, `let p: u4 = 0; port_write(p, 1); return 0;`, `const P: u4 = 0; fn main() -> u8 { port_write(P, 1); return 0; }`, `port_write(1 + 1, 1); return 0;` |

Notes on ids:

* Ids are stable. A new rule gets a new number; a number is never reused, and
  deleting a rule leaves a gap.
* Target-capacity refusals (`target.<name>.*`, for example Ingot-4
  `statics-over-budget` and `bcd-arith-unspecified`, or `no-ports`, N18) are separate (N12) and are not
  in this table. ING02 uses bare codes for these (see "Companion documents").
* The harness verdict "not finished" (N16) is not an id and is not in this table.

### Accepted programs (positive tests of the rules above)

Each program must be *accepted*, with the stated result `r` (and `S` where
statics are involved). They keep the catalogue honest: a rule that refuses too much
fails here. Bodies are the body of `fn main() -> u8 { BODY }`.

| Body | `r` | Rule |
|------|-----|------|
| `// café` then a newline, then `return 0;` | 0 | N15: non-ASCII is allowed in comments |
| `let mut: u8 = 7; return mut;` | 7 | N13: `mut` is not reserved |
| `return 007;` | 7 | N15: leading zeros |
| `return 0xAb;` | 171 | N15: hex digits of either case |
| `let x: u4 = 0; if x == 15 + 1 { return 1; } return 0;` | 1 | N1: `15 + 1` is `u4`, 0 |
| `let x: u4 = 15; if x < ~0 { return 1; } return 0;` | 0 | N1: `~0` is `u4`, 15 |
| `let x: u8 = 15; if x < ~0 { return 1; } return 0;` | 1 | N1: `~0` is `u8`, 255 |
| `let x: u4 = 9; let r: u4 = x << 15; if r == 0 { return 1; } return 0;` | 1 | N4: count 15 on `u4` |
| `let i: u8 = 99; for i: u8 in 0..3 { } return i;` | 99 | N7: loop variable is a new variable |
| `let c: u8 = 0; for i: u8 in 0..3 { for i: u8 in 0..4 { c = c + 1; } } return c;` | 12 | N7: nested loops, inner `i` hides outer `i` |
| `let c: u8 = 7; for i: u8 in 5..3 { c = 0; } return c;` | 7 | N8: a reversed range runs zero times |
| `return 1; let d: u8 = 2;` | 1 | N10: dead code is accepted when it checks |
| `static s: u8 = 5; fn main() -> u8 { let s: u8 = 1; return s; }` (a complete program) | 1, `S` = {s: 5} | N7: a local hides a `static` and leaves it untouched |
| The N6 program with `s = s + f()` | 6, `S` = {s: 6} | N6: the left operand is read first |
| The N6 program with `g(s, f())` | 252, `S` = {s: 10} | N6: arguments are evaluated first to last |
| The N6 program with `a() - b()` | 246, `S` = {s: 11} | N6 |
| 256 `u4` statics, each initialised to 0, and `fn main() -> u8 { return 0; }` | 0, `S` = all 256 statics 0 | N12: exactly 256 nibbles |

---

## Example Programs

All five examples check under the rules above (Example 2 uses the N17 built-ins), and each
states the result a reference interpreter must produce: `r`, the integer 0 to 255
of N11, and the final statics `S` where there are any.

### Example 1: BCD Digit Addition

```nib
// Decimal add of two digits (N3). `+` on bcd wraps at 10, as ADD then DAA with
// the carry discarded. The carry is recovered with a comparison: the wrapped sum
// is smaller than `a` exactly when the true sum was 10 or more.
fn bcd_add(a: bcd, b: bcd) -> bcd {
    return a + b;
}

fn bcd_carry(a: bcd, b: bcd) -> bool {
    let s: bcd = a + b;
    return s < a;
}

fn main() -> u8 {
    // bcd_add(7, 5) is 2 and bcd_carry(7, 5) is true (2 < 7).
    let d: bcd = bcd_add(7, 5);
    if bcd_carry(7, 5) {
        if d == 2 {
            return 1;      // result: 1
        }
    }
    return 0;
}
```

Result: `r` = 1, no statics. (Ingot-4 refuses this program with
`bcd-arith-unspecified`; N12.)

### Example 2: Nibble Extraction

```nib
// `hi` and `lo` (N17) turn a u8 into its two u4 nibbles; `widen` turns a u4 back
// into a u8 so the two can be added.
// high_nibble(0xAB) is 0xA = 10.
fn high_nibble(x: u8) -> u4 {
    return hi(x);
}

// low_nibble(0xAB) is 0xB = 11.
fn low_nibble(x: u8) -> u4 {
    return lo(x);
}

fn main() -> u8 {
    return widen(high_nibble(0xAB)) + widen(low_nibble(0xAB));   // 10 + 11 = 21
}
```

Result: `r` = 21, no statics. The call depth is 1 (`main -> high_nibble`); the
built-ins are not call-graph edges (N10). (Ingot-4 does not yet admit the shifts a
target needs for `hi` and `lo`, so this program cannot run there; see "Companion
documents".)

### Example 3: Counting Loop

```nib
// Sum the integers 0..9 (exclusive end, N8): 0+1+...+8 = 36.
// (To include 9 and get 45, write 0..10.)
static total: u8 = 0;

fn sum_digits() {
    for i: u8 in 0..9 {
        total = total + i;
    }
}

fn main() -> u8 {
    sum_digits();
    return total;
}
```

Result: `r` = 36, `S` = {total: 36}.

### Example 4: Wrapping Counter

```nib
// A 4-bit wrapping counter that rolls over from 15 to 0.
static counter: u4 = 0;

fn tick() {
    counter = counter +% 1;  // +% wraps modulo 16 (N2)
}

fn main() -> u4 {
    for cycle: u8 in 0..255 {   // 255 iterations; `cycle` is unused
        tick();
    }
    return counter;             // 255 mod 16 = 15
}
```

Result: `r` = 15, `S` = {counter: 15}.

### Example 5: Saturating Accumulator

```nib
// A decimal accumulator that sticks at 9 instead of wrapping (N3).
static accumulator: bcd = 0;

fn add_clamped(delta: bcd) {
    accumulator = accumulator +? delta;  // +? clamps at 9, the bcd maximum
}

fn main() -> bcd {
    add_clamped(7);       // 0 +? 7 = 7
    add_clamped(5);       // 7 +? 5 = 12, clamped to 9
    return accumulator;
}
```

Result: `r` = 9, `S` = {accumulator: 9}. (Ingot-4 refuses this program with
`bcd-arith-unspecified`; N12. The `u4` version, with `static accumulator: u4` and
`delta: u4`, clamps at 15 and runs on Ingot-4.)

---

## What Is NOT in Nib v1

These features are intentionally absent in v1. They may appear in future versions or
companion libraries.

| Feature          | Reason for exclusion                                         |
|------------------|--------------------------------------------------------------|
| Multiplication   | 4004 has no MUL instruction; software mul is expensive. Refused: `nib.E25-not-in-v1` |
| Division, remainder | 4004 has no DIV instruction. `/` and `%` refused: `nib.E25-not-in-v1`; a later version must follow N13 |
| While loops      | For loops with const bounds are sufficient for v1. Refused: `nib.E25-not-in-v1` |
| `break`, `continue` | Loops exit only by `return` (N8). Reserved words; any use is `nib.E26-syntax` |
| `else if`        | The grammar has `else` followed by a block only. `nib.E26-syntax` |
| Compound assignment (`+=`), bare `return;`, `let` without a type | Not in the grammar. `nib.E26-syntax` |
| Block comments   | Only `//` comments exist; `/*` lexes as `/` and `*` and is `nib.E25-not-in-v1` (N13) |
| Unary minus      | No signed values; `-1` is `nib.E26-syntax` |
| Pointers/refs    | 4004's addressing model doesn't map well to pointers          |
| Arrays           | Would require dynamic addressing; reserved for v2            |
| Strings          | 4004 has no string support whatsoever                        |
| Floating-point   | 4004 has no FPU; software float is impractical               |
| Signed integers  | 4004 has no signed arithmetic instructions                   |
| Struct/record    | No compound types; 4 primitive types are sufficient          |
| Imports/modules  | Single-file programs only in v1                              |
| Generics         | Not needed given the minimal type system                     |
| Error handling   | No exceptions; error codes via return values                 |

---

## Implementation status

Revisions 0.2.0 and 0.3.0 are specification changes. Revision 0.3.0 (14a, 14b) is implemented by the reference interpreter `nib-semantics` and by the production frontend (S22, remaining gaps listed there). The table lists where the Rust
frontend and the backends differ from the normative section as of the audit of
2026-12-14 (506 probes over 8 backends). Rows are identified by the defect description and the Issue column. "All backends" means the
frontend decides, so every backend inherits the behaviour.

| # | Spec rule | What the implementation does today | Issue |
|---|-----------|------------------------------------|-------|
| S1 | N6 parentheses | A parenthesised expression keeps only its first variable: `(a + b)` over variables gives `a`; `(a+b)&c`, `a + (b & c)`, `a == (b+4)`, `~(a & b)` and `!(x == 4)` are all wrong, silently, on all backends. | #21472 |
| S2 | N3 `bcd` | `bcd` `+` never decimal-adjusts; `+?` does not clamp at 9 (`9 +? 9` folds to 18; the dynamic path gives 10); bcd statics and bcd loop saturation are wrong. Silent on all backends. | #21473 |
| S3 | N7 scope | A `for` variable overwrites an outer variable of the same name (nested `for i` in `for i`; `let i` then `for i`). Silent on all backends. | #21474 |
| S4 | N10 if/else returns | `if { return } else { return }` generates invalid output on LLVM, JVM, CLR and BEAM. | #21475 |
| S5 | N10 void calls | A void call as a statement is invalid on LLVM, WASM and CLR. | #21476 |
| S6 | N4 shifts | Fixed: the LLVM backend lowers `shl`/`shr` with the N4 count rule (a count of the width or more gives 0). | #21477 |
| S7 | N5 `bool` values | Fixed: a `bool` return, static or argument produced from a comparison failed on LLVM and WASM (`ret i1` of an `i64`; an `i32` where an `i64` was declared). `iir-to-llvm` and `iir-to-wasm` now convert at those boundaries. The `lang_matrix` rows cover the reproducers on all eight backends. | #21478 |
| S8 | N1, N5 `bool` | Fixed: `true` and `false` are `bool` primaries in every expression position (`if true`, `let b: bool = true`, a `bool` argument, `!!true`, a `const`, a `bool` return). The Nib IIR lowering emits a `bool` `const` for them; before, it reported `primary: primary`. A comparison is `bool` whatever its operand type, so `let b: bool = x > y` is accepted. | #21479 |
| S9 | N11 entry | A void `main` yields a garbage exit code (native, LLVM), no exit code (WASM) or a link error (JVM, BEAM harness). A program with no `main` is accepted by the frontend and dies in the backend or by signal on native. | #21480 |
| S10 | N1 lexing | `$`, `#`, `@`, `"`, NUL, control bytes, a BOM, non-ASCII identifiers, a string or array type, and a very large source panic with "Nib tokenization failed" instead of returning `nib.E26-syntax`. | #21040 |
| S11 | N10 call checks | Accepted but must be refused: return-type mismatch; missing return on a path; wrong arity (too many arguments silently runs); unknown function or variable (fails only at link or VM time); argument-type mismatch; `u4` compared with `u8`; integer used as a condition, with `!` or with `&&`/`\|\|`. The checker's `return` arm discards the type. | #21481 |
| S12 | N10 recursion and depth | Direct and indirect recursion, `main` calling itself (native then segfaults), and call chains of depth 3 and 5 are accepted. | #21425, #21454 |
| S13 | N12 statics | 170 `u8` statics (340 nibbles) are accepted; no static-size check exists. | #21486, #21424 |
| S14 | N8 bounds | A `for` bound that is a parameter, `let`, `static` or call is accepted. | #21481, #21486 |
| S15 | N1 literals | `let a: u8 = 256`, `300`, `return 300;`, `bcd = 15`, `for i: u4 in 0..16` and `for i: u8 in 0..256` are accepted (the raw VM holds 256 or 300 in a `u8`; the exit code hides it with `& 0xFF`). | #21481 |
| S16 | N7, N11 duplicates | Duplicate `fn`, parameter, `let`, `static`, and `const`-versus-`static` names are accepted; so is assignment to a `const`. | #21481 |
| S17 | N3 `bcd` operators | `-`, `+%` and `&` on `bcd` are accepted. | #21481 |
| S18 | N11 `main` signature | `main(x: u8)` is accepted. | #21480, #21481 |
| S19 | N13 not in v1 | `while`, `*`, `/` and `print(...)` are accepted by the frontend and by the grammar file (`while_stmt`); `lang_matrix` tests `*`. Decision D3: remove them. `/` by zero currently traps or raises SIGFPE on each backend. | #21486 |
| S20 | Examples | The old examples 1 to 3 were rejected by the real type checker (bcd operands to a `u4` result; `u8` result of `(x & 0xF0) >> 4` assigned to `u4`; `u8 + bcd`), and example 3's comment said 45 for `0..9` (the sum is 36). Examples 4 and 5 failed on several backends because of S5. Corrected in this revision. | #21483 |
| S21 | Tests | `lang_matrix` asserts exit codes only (`& 0xFF`), uses almost only constant results, and has no negative test for any refusal. The JIT column falls back to the interpreter for many shapes. | #21482 |
| S22 | N17 (14a, 14b) | The production frontend (`nib-type-checker`, `nib-iir-compiler`, and the Route A `nib-ir-compiler`) now implements the four built-ins and E28. Remaining: `hi` is refused by Route A (the 4004 compiler IR has no shift); the JIT column does not run these rows as compiled code (#21482); `digit` of a bcd value produced by `+`/`+?` inherits the bcd arithmetic defect (#21473). | #21520 |
| S23 | N18 port built-ins | Implemented by the reference interpreter, the frontend, `vm-core` and the `intel4004` column. Remaining: the 4004 code generator is straight-line only, so the looping demos (blink forever, a counter written with `for`) compile only for the VM; no settable input pins, so a button cannot be simulated (#22964); the production checker accepts a parenthesised void call statement such as `(g());`, which N10 refuses as E23 (this predates N18 and applies to user functions too). | #22963, #21446, #22964 |

The audit of 2026-12-14 predates the rules added in revision 0.2.1 (the literal
typing algorithm and id precedence of N1, the scope rules of N7 for a `for` variable
against a `let` and for a local against a function name, E22 for every call of
`main`, the closed E25 list, N15, N16, and the observables of N11). What the
current implementation does with them has not been audited, and no row above
claims it. The rows are to be filed as issues when the reference interpreter lands.

Earlier plan table (phases 1 to 8 of the Python stack) is withdrawn from this
document; the work is tracked in GitHub Issues.


### Companion documents

* **NIB01** (the 4004 backend) carries a superseded banner: it names `ANL`, `ORL`
  and `XRL`, which are not 4004 instructions, and it has its own RAM layout, which
  must use the 128-byte data RAM of N12.
* **NIB04** is superseded where it disagrees with this document, specifically
  `while`, `let mut` and `print` (see the banner at the top of NIB04).
* **`code/grammars/nib/nib.tokens` and `nib.grammar`** follow-ups (this document does
  not edit them): remove `while_stmt` and `mul_expr`; add `u4 u8 bcd bool break
  continue` to the keyword list (N15; until then this document wins for those six, #21486); correct the stale comments in `nib.tokens`
  (160 bytes of RAM, `ANL`/`ORL`/`XRL` as 4004 instructions, `while` as an accepted
  loop, and "may raise a compile-time error" for `+`).
* **ING02 follow-ups.** This document does not edit ING02. The following
  differences are to be resolved in the PR that carries ING02:
  1. **Corpus row B6** (`while` with a `u4` counter, nested `if`/`else`) tests a
     construct that is not in Nib v1 (D3, `nib.E25-not-in-v1`). Drop it, or rewrite
     it as a constant-bound `for` loop with a nested `if`/`else`.
  2. **Same-block redeclaration.** ING02 section 3.2 and section 8.2 treat
     `let t: u4; let t: u8;` in one block as legal; NIB00 makes it
     `nib.E12-duplicate-local` (N7).
  3. **Unreachable call cycles.** ING02 section 3.3 (Q7) treats a call cycle that
     `main` cannot reach as a note; NIB00 makes every cycle
     `nib.E15-recursion`, reachable or not (N10).
  4. **Target ids.** NIB00 names target refusals `target.<name>.*` (N12); ING02 uses
     bare codes (`statics-over-budget`, `bcd-arith-unspecified`).
  5. **RAM size.** ING02 line 87 says 160 bytes; the language limit is 128 bytes
     (N12).
  6. **Shifts.** ING02 refuses shifts in v0, so Example 2 (which needs `>>` in its
     0.2.0 form, and `hi`/`lo`) cannot run on Ingot-4 until ING02 admits shifts or the
     conversions.
  7. **Corpus row B5** ("all 256 pairs") cannot loop to the top value of its type
     (N8); it needs the top value tested outside the loop.
  8. **Frontend codes.** ING02's own codes `const-range`, `for-bound-range`,
     `recursion`, `call-depth` and `shadowed-binding` duplicate E01, E15 and E16;
     `shadowed-binding` refuses shadowing that N7 allows.
  9. **Observed locals.** ING02 section 4.2 and section 7 observe `main`'s locals and
     append `return x;`; the NIB00 result is only `(r, S)` (N11), so a corpus row
     must expose its value through the return or a static.
  10. **`print` rows.** ING02 still has `print` corpus rows; `print` is an unknown
      function, E10.
  ING02 section 11.2's decisions on statics, `bcd` and ROM size are recorded in N12.

---

## Version History

| Version | Date       | Description                  |
|---------|------------|------------------------------|
| 0.1.0   | 2026-04-12 | Initial specification draft  |
| 0.2.0   | 2026-12-14 | Normative semantics (N1 to N14), refusal catalogue, corrected examples, RAM fixed at 128 bytes, `bcd` operators fixed, implementation status |
| 0.2.1   | 2026-12-14 | Review revision: literal typing algorithm and id precedence (N1), closed E25 list and E22 for all calls of `main` (N13, N10), scope and namespace rules (N7), lexical rules (N15), implementation limits and fuel (N16), observables (N11), companion-document conflicts, hardware corrections; proposals 14a (conversion built-ins) and 14b (mixed precedence, E28) in N17 (accepted in 0.3.0) |
| 0.2.2   | 2026-12-14 | Second and third review rounds: acyclic-only call depth (E15 wins over E16), built-ins in the global function namespace, lexical errors win over E25, the six extra keywords carved out of `nib.tokens` until #21486, global visibility in bodies, the `for`-variable bound in E18, limited-quantity list, E05 for a literal returned from a void function, ING02 follow-ups 8 to 10, complete single-violation examples |
| 0.2.3   | 2026-12-14 | From the reference-interpreter review: control characters and non-LF line breaks refused inside comments, any call in an initialiser is E24, a parenthesised void call is E23, the E25 `while` rule stated as brace depth 1 or more |
| 0.3.0   | 2026-12-14 | Owner decisions 14a and 14b accepted and made normative: conversion built-ins `lo`, `hi`, `widen`, `digit` and `nib.E28-mixed-precedence`; all tags and rejected-alternatives removed, N17 is normative; implemented in the reference interpreter, production frontend tracked in #21520 (S22) |
| 0.4.0   | 2026-12-25 | N18 port I/O built-ins `port_read`, `port_write`, `ram_port_write` (#22963, owner-approved), `nib.E29-port-selector`, `target.<name>.no-ports`, the port event log in the run result, the IIR and 4004 lowering |
