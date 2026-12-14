# NIB00 — Nib Language Specification

> Tracking: #21484 (this revision), epic #21471.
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

1. **Expresses overflow semantics explicitly** — `+%` wraps, `+?` saturates
2. **Enforces hardware constraints statically** — call depth, RAM usage, no recursion
3. **Gives the compiler enough information** to generate correct 4004 code
4. **Reads like modern code** while producing code that would run on 1971 silicon

### Relationship to the Coding-Adventures Stack

Nib sits on top of the existing Intel 4004 simulator layer:

```
Logic Gates → Arithmetic → 4004 Gate-Level → 4004 Behavioral Simulator
                                                          ↑
Nib Source → [Lexer] → [Parser] → [Semantic Checker] → [4004 Code Generator] → ROM Binary
```

The Nib compiler does NOT go through the generic VM layer. It targets 4004 assembly
directly, then assembles to Intel HEX format for burning to ROM.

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

Consequence: **maximum call depth is 3**. If you have function A calling function B
calling function C calling function D, function D has no way to return — it would
need a 4th stack level that does not exist.

Nib enforces: the static call graph must have depth ≤ 2 edges from `main` (one
stack entry belongs to the harness's call into `main`, so `main → f → g` is the
deepest allowed). See N10 for the exact definition.

### RAM

The 4004's RAM is organized in a hierarchy of banks → registers → characters:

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
- Logical operations (AND, OR, XOR, complement)
- Rotate (RAL/RAR — rotate accumulator left/right through carry)
- Increment/decrement for registers and pairs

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
| `&`      | Bitwise AND       | u4, u8       | ANL instruction on the 4004.                     |
| `\|`     | Bitwise OR        | u4, u8       | ORL instruction on the 4004.                     |
| `^`      | Bitwise XOR       | u4, u8       | XRL instruction on the 4004.                     |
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
normative statement of this table.)

---

## Grammar Reference

The complete grammar in EBNF notation (matches `code/grammars/nib/nib.grammar` once `while_stmt` is removed from that file, N13):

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

The Nib compiler statically enforces the following invariants. A program that violates
any of these is rejected at compile time with a descriptive error message.

### 1. Call Depth ≤ 2

The Intel 4004 has a 3-level hardware call stack. Level 1 is always occupied by the
return address of the currently-executing function. This leaves 2 levels for nested
calls.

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
nibbles), the 4004's general data RAM (N12). The compiler sums the sizes of all static variables:

- `u4` = 1 nibble
- `u8` = 2 nibbles
- `bcd` = 1 nibble
- `bool` = 1 nibble

If the total exceeds 256 nibbles, compilation fails (`nib.E17-static-ram`).

### 3. No Recursion

A function may not call itself, directly or indirectly. The compiler checks the static
call graph (all functions, reachable or not) for cycles. Any cycle (even indirect:
A→B→A, and `main` calling itself) is a compile error (`nib.E15-recursion`).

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

This restriction exists because the 4004's DJNZ (decrement and jump) loop pattern
requires the trip count to be loaded into a register at loop entry. If the bound is
a variable, computing the trip count requires subtraction and potentially overflow
checks, which eat precious instructions and registers.

---

## Normative semantics (v1)

**Revision 0.2.0, 2026-12-14.** This section, the "Refusal catalogue" and the
corrected "Example Programs" are *normative*. They are written so that an
independent reference interpreter can be built from them alone, and so that every
rule is checkable by a test. Where the earlier prose in this document (Overview,
hardware background, "Type System", "Operators") is looser than this section, this
section wins. Where NIB01, NIB02, NIB04 or the grammar file disagree with this
section, this section wins (see "Implementation status" for the current
differences).

Words used for assurance follow VER31 section 4: a rule here is *tested* when a
conformance program exercises it, and *exhaustive* only when a claim states
`"domain": "full"` (which VER31 says no report can emit today). Nothing in this
document says a rule is *proved*. The intended evidence is in "Assurance targets"
at the end of this section.

Decisions of record (owner, 2026-12-14) that this section implements:

| # | Decision | Where it lands |
|---|----------|----------------|
| D1 | Division by zero is a defined value, RISC-V style. Moot in v1 because `/` and `%` are not in v1. | "Reserved for a later version" |
| D2 | Plain `+` and `-` wrap silently modulo 2^N, exactly like `+%`. `+?` stays saturating. | "Integer arithmetic" |
| D3 | The spec wins over the implementation: `while`, `*`, `/` and `%` are removed from the implementation. v1 has constant-bound `for` loops only. | "Not in v1", catalogue `nib.E25` |
| D4 | Reference semantics is a Rust interpreter over the typed Nib AST, independent of the compiler, built first. | "Assurance targets" |
| D5 | (ING02 section 11.2) Statics live in registers on Ingot-4; `bcd` arithmetic is refused on Ingot-4; the Ingot-4 ROM is 256 bytes. | "Targets and language limits" |

### N1. Values and types

Every expression has exactly one static type, one of `u4`, `u8`, `bcd`, `bool`, or
"no value" (the result of calling a function declared without `->`). There are no
implicit conversions between types, and v1 has no cast operator. Consequence: a
`u8` value can never become a `u4` value in v1 (there is no narrowing), so
nibble-extraction code must stay in `u8` (see Example 2).

| Type | Values | Notes |
|------|--------|-------|
| `u4` | the integers 0 to 15 | |
| `u8` | the integers 0 to 255 | |
| `bcd` | the integers 0 to 9 | The values 10 to 15 do not exist. No operation may produce them (N3). |
| `bool` | `0` (`false`) or `1` (`true`) | Canonical: no other value exists. To a harness, `false` is 0 and `true` is 1. |

**Integer literals.** A decimal literal (`0`, `42`) or hex literal (`0x2A`, any
case of `x` and of the digits, as the lexer defines them) is an *untyped* literal.
It takes its type from context and is then range-checked against that type:

1. If the literal is an operand of a binary arithmetic, bitwise, shift or
   comparison operator whose other operand has a type, it takes that type.
2. Otherwise, if it appears where a type is expected (the initialiser of `let`,
   `const` or `static`; the right side of `=`; an argument; a `return` value; a
   `for` bound), it takes the expected type.
3. Otherwise (a comparison whose two operands are both untyped literals, for
   example `3 < 4`) it takes the type `u8`.
4. A literal whose value does not fit its type is the compile error
   `nib.E01-literal-range`. This applies to every literal token separately,
   before any operator is applied, so `let a: u8 = 300;`, `let a: u4 = 16;`,
   `let d: bcd = 10;`, `256 > 255` and `for i: u8 in 0..256` are all errors, and
   `let a: u8 = 200 + 100;` is *not* (each literal fits; the sum wraps to 44).
5. A decimal or hex literal too large for any type (for example 2^64 or more) is
   also `nib.E01-literal-range`, never a panic. There is no unary minus in v1, so
   `-1` is a syntax error (`nib.E26-syntax`).
6. A literal used as a `bool` (`let b: bool = 1;`) is `nib.E02-type-mismatch`.
   Only `true` and `false` are `bool` literals.

A *constant expression* is a literal, `true`, `false`, a `const` name, or an
operator or parenthesis applied to constant expressions. It is typed and
evaluated with the ordinary rules below. A function call is never constant.

### N2. Integer arithmetic (`u4`, `u8`)

Let N be 4 for `u4` and 8 for `u8`, and M = 2^N (so M is 16 or 256). Both operands
of a binary operator must have the same type T (after rule 1 of N1); the result
has type T. All results are in 0 to M-1.

| Op | Result | Notes |
|----|--------|-------|
| `a + b` | `(a + b) mod M` | Wraps silently (D2). No warning is required. Identical to `+%`. |
| `a - b` | `(a - b) mod M`, taken in the non-negative range | `0 - 1` is `M-1`: 15 for `u4`, 255 for `u8`. Wraps silently (D2). |
| `a +% b` | `(a + b) mod M` | Explicit wrap. Same value as `+`. |
| `a +? b` | `min(a + b, M-1)` | Saturates at the type maximum: 15 for `u4`, 255 for `u8`. |

There is **no saturating subtract** in v1 (no `-?` token). `-` never saturates.
There is no unary minus. `+` and `+%` are the same operation; the spelling `+%`
documents intent and the two must never differ in value.

Worked values (each row is a test):

| Expression | Type | Result |
|------------|------|--------|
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
carry-out reads it with a comparison, as in Example 1.

A `bcd` expression can never have a value outside 0 to 9; a conforming
implementation must not let one escape, in a variable, a static, a parameter, a
return value or the exit code.

### N4. Bitwise operators and shifts (`u4`, `u8`)

| Op | Meaning | Types |
|----|---------|-------|
| `a & b`, `a \| b`, `a ^ b` | bit-wise AND, OR, XOR of N-bit operands | both operands the same type T, result T |
| `~a` | `(M-1) - a`, that is, all N bits flipped | `u4` or `u8`; result same type |
| `a << n` | `(a * 2^n) mod M` when n < N; **0 when n >= N** | `a` is T, `n` is also T (a literal count takes T), result T |
| `a >> n` | `floor(a / 2^n)` when n < N; **0 when n >= N** | same |

Shifts are logical (zero-fill), never arithmetic. A shift count of N or more gives
0 and is *not* an error and *not* a wrap of the count (so `1 << 8` as `u8` is 0,
and `a << 4` as `u4` is 0). A shift count is never reduced modulo N. Bits shifted
out of the top are discarded: as `u4`, `9 << 1` is 2; as `u8`, `255 << 4` is 240.
Worked values: `~5` as `u4` is 10; `~5` as `u8` is 250; `0xAB >> 4` as `u8` is 10;
`1 << 7` as `u8` is 128; `1 << 8` as `u8` is 0; `15 >> 4` as `u4` is 0.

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
* `a < b < c` parses as `(a < b) < c`, which compares a `bool` with a number, and
  is `nib.E02-type-mismatch` (or `nib.E03-operator-type` when `c` is also `bool`).
* `&&` and `||` take two `bool` operands and give `bool`. They **short-circuit**:
  in `a && b`, if `a` is `false` then `b` is not evaluated at all (no call in `b`
  runs, no static it modifies changes); in `a || b`, if `a` is `true` then `b` is
  not evaluated. Test program (result 0, because `bump()` never runs; with
  `||` and `true` in place of `&&` and `false` the result is also 0):

  ```nib
  static hits: u8 = 0;
  fn bump() -> bool { hits = hits + 1; return true; }
  fn main() -> u8 { if false && bump() { return 1; } return hits; }
  ```

* `!` takes a `bool` and gives `bool`. `!x` where `x` is `u4`, `u8` or `bcd` is
  `nib.E03-operator-type`; so is `&&` or `||` on a non-`bool` operand.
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

So `a + b & c` is `a + (b & c)`, and `a & b | c` is `(a & b) | c`. A parenthesised
expression has exactly the value and type of the expression inside it, whatever
that expression is (an implementation that keeps only the first variable inside
the parentheses is wrong).

**Evaluation order is left to right, everywhere.** The left operand of a binary
operator is evaluated before the right one. The arguments of a call are evaluated
in order, first to last, before the call runs. In `x = e;` the expression `e` is
evaluated, then stored. Only function calls can have side effects (by assigning to statics), so the order
is observable through them. Test program (result 246, because `a()` runs first and
returns 1, `b()` then returns 11, and 1 - 11 wraps to 246; the reverse order would
give 255):

```nib
static s: u8 = 0;
fn a() -> u8 { s = s + 1; return s; }
fn b() -> u8 { s = s + 10; return s; }
fn main() -> u8 { return a() - b(); }
```

### N7. Variables, scope and assignment

* `const NAME: T = e;` is a named constant. `static NAME: T = e;` is a mutable
  global. `let NAME: T = e;` is a mutable local. Function parameters are mutable
  locals (the caller's value is copied in; assigning to a parameter never changes
  the caller).
* A `const` cannot be assigned: `nib.E13-assign-const`. A `for` variable cannot be
  assigned: `nib.E14-assign-loop-var`. A `let`, a parameter and a `static` can.
* **Block scope.** A `let` is visible from the end of its own statement to the end
  of its enclosing block. Parameters are in the function's outermost block. A
  `for` variable is visible only inside that loop's body block.
* **Shadowing is allowed across scopes.** A name declared in an inner block (a
  `let` or a `for` variable) hides a same-named outer local, parameter, `static`
  or `const` for the rest of the inner block, and does **not** change the outer
  one. After the inner block ends the outer name is visible again with its value
  untouched. So this returns 99, not 3:
  `let i: u8 = 99; for i: u8 in 0..3 { } return i;`
  and this returns 12, not 4 (the inner `i` hides the outer `i`; `c` is the outer
  `let`):
  `let c: u8 = 0; for i: u8 in 0..3 { for i: u8 in 0..4 { c = c + 1; } } return c;`
* **Redeclaration in the same scope is an error**: two `let`s of one name in one
  block, a `let` with the name of a parameter, or two parameters with one name, are
  `nib.E12-duplicate-local`. (Parameters and the function body's top-level
  statements are one scope.)
* Using a name that is not in scope is `nib.E09-unknown-name`. A `let` cannot refer
  to itself in its own initialiser (`let x: u8 = x;` refers to an outer `x` or is
  `nib.E09-unknown-name`).
* **Global namespace.** Every `fn`, `const` and `static` name lives in one global
  namespace. Two declarations of one name, of any kinds (two `fn`s, a `const` and a
  `static`, a `fn` and a `const`), are `nib.E11-duplicate-global`. Locals may shadow
  globals (above). Functions may be called before they are declared in the file.
* Assigning a value of a different type than the target's is `nib.E02-type-mismatch`.

### N8. `for` loops

`for i: T in lo .. hi { body }`

* `T` must be `u4`, `u8` or `bcd`. A `bool` loop variable is `nib.E19-for-var-type`.
* `lo` and `hi` are typed `T` (literals take `T`; any other operand must already be
  `T`) and must be *constant expressions* (N1). A bound that mentions a parameter,
  `let`, `static` or call is `nib.E18-for-bound-nonconst`. Both bounds must be in
  range for `T`, so a `u4` loop cannot have `hi = 16`, and a `u8` loop cannot have
  `hi = 256`; the greatest iteration count is therefore 15 (`u4`), 255 (`u8`) or 9
  (`bcd`) when counting from 0.
* The range is **half-open**: the variable takes the values `lo, lo+1, ..., hi-1`,
  in that order, and the body runs once per value. The number of iterations is
  `hi - lo` when `hi > lo`, and **0 when `hi <= lo`** (an empty or reversed range
  is not an error and runs the body zero times).
* `hi` is evaluated once, before the first iteration. (Because bounds are constant,
  this is a property of the language, and an implementation may fold them.)
* The loop variable is a fresh variable in the body's scope (N7), initialised to
  `lo` and given each next value at the start of each iteration. It is read-only.
  It cannot be seen after the loop. Because the variable is read-only and the
  bounds are constant, the trip count cannot depend on the body.
* A `return` inside the body leaves the function at once.

### N9. Statics and constants

* A `const` or `static` initialiser must be a constant expression (N1) built from
  literals and `const`s declared *earlier in the file*. It may not name a `static`
  or call a function: `nib.E24-nonconst-init`. Its type must equal the declared
  type exactly (literals take the declared type, N1).
* All statics are initialised **before `main` starts**, in **declaration order**,
  each with the declared width (a `u4` static holds 0 to 15 at all times, a `bcd`
  static 0 to 9). Because initialisers are constant, the order is unobservable in
  v1; it is fixed so that a later version that relaxes the rule keeps a defined
  meaning. A static not yet reached by `main` still holds its initialiser value.
* A static keeps its value across calls and is shared by all functions. Nib has no
  static initialisation per call and no uninitialised storage.
* A `static` is the only data that survives a function return.

### N10. Functions and calls

* A call `f(a1, ..., an)` must name a declared `fn` (else
  `nib.E10-unknown-function`; Nib has no built-in functions, so `print(x)` is an
  unknown function) and pass exactly as many arguments as `f` has parameters (else
  `nib.E07-arity`, for too few and for too many). Each argument must have *exactly*
  the declared parameter type, after literal typing (else `nib.E08-arg-type`).
  Arguments are passed by value.
* A function declared without `->` is *void*. Its call is a statement, never a
  value: using it as an operand, initialiser, argument or `return` value is
  `nib.E23-void-value`. A call to a non-void function may also be used as a
  statement; its result is discarded.
* `return e;` in a function with return type `T` requires `e` of type exactly `T`
  (`nib.E05-return-type`). `return e;` in a void function is
  `nib.E05-return-type`. v1 has no bare `return;`; a void function finishes when
  its body ends.
* **Missing return.** In a function with a return type, *every* path from the entry
  to the end of the body must pass through a `return`, else
  `nib.E06-missing-return`. The rule is syntactic: a statement list *definitely
  returns* if one of its statements is a `return`, or is an `if` with an `else`
  where both blocks definitely return. A `for` loop never counts (its body might
  run zero times). Statements after a definite return are allowed (they are dead).
  So an `if/else` whose branches both return needs no further `return`; an `if`
  without `else` followed by nothing is `nib.E06-missing-return`.
* **No recursion.** Build the static call graph over *all* functions in the
  program (an edge `A -> B` for each call of `B` in the body of `A`, whether or not
  the call is reachable at run time). Any cycle, including a self-edge and
  including a cycle among functions never called from `main`, is
  `nib.E15-recursion`. `main` calling itself is a cycle.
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
* Nothing may call `main`: `nib.E22-call-main` (this also keeps `main` out of any
  cycle for a clearer message).
* The same function called from several places, or twice in one expression, is
  fine; depth is about the longest chain, not the number of calls.

### N11. Entry point and the result a harness sees

* A program must declare exactly one function named `main`; none is
  `nib.E20-no-main` (this covers the empty program), and two are
  `nib.E11-duplicate-global`.
* `main` takes no parameters and is `fn main()` or `fn main() -> T` for `T` one of
  `u4`, `u8`, `bcd`, `bool`; anything else is `nib.E21-main-signature`.
* Running a program means: initialise the statics (N9), then run the body of `main`.
  The *result* of the run is an integer 0 to 255:
  the value of the `return` for `-> u4`, `-> u8` and `-> bcd`; 0 or 1 for
  `-> bool`; and **0 for a void `main`** (it "returns" 0 to the harness). A
  harness that can see only an exit code sees this value (it is already within
  0 to 255). Effects of a void `main` are observable only through statics, in an
  interpreter that exposes them.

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
with `nib.E25-not-in-v1`, and the grammar file `code/grammars/nib/nib.grammar` must
not contain `while_stmt` or a multiplication level. Also refused with
`nib.E25-not-in-v1`: `let mut` and any other construct the grammar does not
define. The `print` of NIB04 is not a Nib construct (an unknown function,
`nib.E10-unknown-function`). `*`, `/` and `%` must be recognised by the lexer as reserved tokens, so that
`nib.E25-not-in-v1` is reported rather than a character error.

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
  every worked-value table above is a set of positive tests. These give the
  *tested* rung.
* **Operator kernel.** For `u4` there are 256 operand pairs and for `u8` 65,536.
  The u4 and u8 operator kernel (`+`, `-`, `+%`, `+?`, `&`, `|`, `^`, `~`, shifts and
  the six comparisons) is small enough to enumerate over every pair against the
  interpreter, and to model in Warrant. Such a claim would be reported as
  `exhaustive` (rung 2) only if its report states the full domain, which VER31 does
  not yet allow, so until then it is reported as *tested*, with the case count.
  This section makes no *proved* claim.


---

## Refusal catalogue

Every row is a compile error. A conforming implementation, given the example,
**must** refuse it with the id shown (the id is what tests match; message wording
is free), must do so without panicking, and must refuse at compile time (not at
link or run time). The rule column points at the section that defines the rule.
Every row is also the specification of one negative conformance test; a rule with
no row here has no refusal.

Example convention: a program starting with `fn`, `static` or `const` is complete.
Any other example is the body of `fn main() -> u8 { BODY }`, and ends in its own
`return 0;`. Each example breaks exactly one rule. Which id is reported for a program that
breaks several is unspecified, so tests use single-violation programs.

| Id | Rule | Example program |
|----|------|-----------------|
| `nib.E01-literal-range` | A literal does not fit its type (N1). | `let a: u8 = 300; return 0;`; also `let a: u4 = 16;`, `let d: bcd = 10;`, `if 256 > 255 { return 1; } return 0;`, `for i: u8 in 0..256 { }`, `return 300;` |
| `nib.E02-type-mismatch` | Operands, initialiser, assignment target or comparison sides have different types, or a number used as `bool` (N1, N2, N5, N7). | `let a: u4 = 1; let b: u8 = 2; let c: u8 = a + b; return 0;`; also `let b: bool = 1; return 0;`, `fn f(a: u4, b: u8) -> bool { return a < b; } fn main() -> u8 { return 0; }` |
| `nib.E03-operator-type` | An operator is not defined for its operand type: `-`, `+%`, `&`, `\|`, `^`, `~`, shifts on `bcd`; any arithmetic or bitwise on `bool`; `!`, `&&`, `\|\|` on a number; `<` on `bool` (N3, N4, N5). | `let a: bcd = 5; let b: bcd = a - 1; return 0;`; also `let a: bcd = 5; let b: bcd = a +% 1;`, `let a: bcd = 5; let b: bcd = a & 1;`, `let x: u8 = 1; let b: bool = !x;`, `let t: bool = true; let u: bool = t & t;` |
| `nib.E04-condition-not-bool` | An `if` condition is not `bool` (N5). | `if 5 { return 1; } return 0;`; also `let x: u8 = 1; if x { return 1; } return 0;` |
| `nib.E05-return-type` | `return` value has the wrong type, or a value is returned from a void function (N10). | `fn f() -> bool { return 1; } fn main() -> u8 { return 0; }`; also `fn f(x: u8) -> u4 { return x; } fn main() -> u8 { return 0; }`, `fn f() { return 3; } fn main() -> u8 { return 0; }` |
| `nib.E06-missing-return` | A non-void function has a path with no `return` (N10). | `fn main() -> u8 { }`; also `fn f(a: u8) -> u8 { if a > 1 { return 1; } } fn main() -> u8 { return f(2); }` |
| `nib.E07-arity` | A call passes too few or too many arguments (N10). | `fn f(a: u8, b: u8) -> u8 { return a; } fn main() -> u8 { return f(1); }`; also `fn f(a: u8) -> u8 { return a; } fn main() -> u8 { return f(1, 2); }` |
| `nib.E08-arg-type` | An argument's type is not the parameter's type exactly (N10). | `fn f(a: u4) -> u4 { return a; } fn main() -> u8 { let x: u8 = 1; let y: u4 = f(x); return 0; }` |
| `nib.E09-unknown-name` | A variable is not in scope (N7). | `return y;` ; also `x = 1; return 0;` |
| `nib.E10-unknown-function` | A call names no declared function; includes `print` (N10, N13). | `return g();`; also `print(1); return 0;` |
| `nib.E11-duplicate-global` | Two `fn`, `const`, `static` declarations share a name, or two `main` (N7, N11). | `fn f() { } fn f() { } fn main() -> u8 { return 0; }`; also `const A: u8 = 1; static A: u8 = 2; fn main() -> u8 { return 0; }` |
| `nib.E12-duplicate-local` | Same name twice in one scope, parameters included (N7). | `let a: u8 = 1; let a: u8 = 2; return 0;`; also `fn f(a: u8, a: u8) -> u8 { return a; } fn main() -> u8 { return 0; }`, `fn f(a: u8) -> u8 { let a: u8 = 1; return a; } fn main() -> u8 { return 0; }` |
| `nib.E13-assign-const` | Assignment to a `const` (N7). | `const K: u8 = 1; fn main() -> u8 { K = 2; return 0; }` |
| `nib.E14-assign-loop-var` | Assignment to a `for` variable (N7). | `for i: u8 in 0..3 { i = 1; } return 0;` |
| `nib.E15-recursion` | The call graph has a cycle (N10). | `fn main() -> u8 { return main(); }`; also `fn f(n: u8) -> u8 { return f(n - 1); } fn main() -> u8 { return 0; }`, `fn a() -> u8 { return b(); } fn b() -> u8 { return a(); } fn main() -> u8 { return 0; }` (cycle among functions `main` never calls) |
| `nib.E16-call-depth` | Longest call path from `main` has more than 2 edges (N10). | `fn d() -> u8 { return 1; } fn c() -> u8 { return d(); } fn b() -> u8 { return c(); } fn main() -> u8 { return b(); }` (depth 3). The accepted boundary: `fn c() -> u8 { return 1; } fn b() -> u8 { return c(); } fn main() -> u8 { return b(); }` (depth 2) |
| `nib.E17-static-ram` | Statics total more than 256 nibbles (128 bytes) (N12). | 129 statics of `u8` (258 nibbles), `static s0: u8 = 0;` through `static s128: u8 = 0;`, plus `fn main() -> u8 { return 0; }`. The accepted boundary: exactly 128 `u8` statics (256 nibbles) |
| `nib.E18-for-bound-nonconst` | A `for` bound is not a constant expression (N8). | `let n: u8 = 3; for i: u8 in 0..n { } return 0;`; also a parameter, a `static`, or a call as a bound |
| `nib.E19-for-var-type` | A `for` variable has type `bool` (N8). | `for i: bool in 0..1 { } return 0;` |
| `nib.E20-no-main` | The program has no `main` (N11). | `fn answer() -> u8 { return 42; }`; also the empty program |
| `nib.E21-main-signature` | `main` has parameters (N11). | `fn main(x: u8) -> u8 { return x; }` |
| `nib.E22-call-main` | A function calls `main` (N10). | `fn f() -> u8 { return main(); } fn main() -> u8 { return 0; }` |
| `nib.E23-void-value` | A void call is used as a value (N10). | `fn g() { } fn main() -> u8 { let x: u8 = g(); return x; }` |
| `nib.E24-nonconst-init` | A `const` or `static` initialiser is not a constant expression (N9). | `fn f() -> u8 { return 1; } static a: u8 = f(); fn main() -> u8 { return 0; }`; also `static a: u8 = 1; static b: u8 = a; fn main() -> u8 { return 0; }`, `const K: u8 = L; const L: u8 = 1; fn main() -> u8 { return 0; }` |
| `nib.E25-not-in-v1` | Syntax removed from or never in v1: `while`, `*`, `/`, `%`, `let mut` (N13). | `let n: u8 = 0; while n < 3 { n = n + 1; } return n;`; also `return 2 * 3;`, `return 6 / 2;`, `return 6 % 4;`, `let mut n: u8 = 0; return n;` |
| `nib.E26-syntax` | Any other lexical or syntax error: missing `;`, stray character (`$`, `#`, `@`, `"`), NUL or control byte, non-ASCII identifier, unterminated block comment, a keyword used as a name, a bad hex literal, unary minus, a type name that is not `u4 u8 bcd bool`, a string or array type. Never a panic (N1). | `let a: u8 = 1 return a;`; also `return $;`, `let s: u8 = "hi"; return 0;`, `return -1;` |

Notes on ids:

* Ids are stable. A new rule gets a new number; a number is never reused, and
  deleting a rule leaves a gap.
* Target-capacity refusals (`target.<name>.*`, for example Ingot-4
  `statics-over-budget` and `bcd-arith-unspecified`) are separate (N12) and are not
  in this table.


---

## Example Programs

All five examples type-check under the rules above, and each comment states the
result a reference interpreter must produce (the "result" is N11's integer 0 to 255).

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
    // bcd_add(7, 5) is 2 and bcd_carry(7, 5) is true.
    let digit: bcd = bcd_add(7, 5);
    if bcd_carry(7, 5) {
        if digit == 2 {
            return 1;      // result: 1
        }
    }
    return 0;
}
```

Result: 1. (Note: Ingot-4 refuses this program with `bcd-arith-unspecified`; N12.)

### Example 2: Nibble Extraction

```nib
// v1 has no narrowing conversion (N1), so the high and low nibbles of a u8 are
// returned as u8 values in 0..15, not as u4.
// high_nibble(0xAB) is 0xA. Precedence: `&` binds tighter than `>>` (N6), and the
// parentheses are kept for the reader.
fn high_nibble(x: u8) -> u8 {
    return (x & 0xF0) >> 4;
}

// low_nibble(0xAB) is 0xB.
fn low_nibble(x: u8) -> u8 {
    return x & 0x0F;
}

fn main() -> u8 {
    return high_nibble(0xAB) + low_nibble(0xAB);   // 10 + 11 = 21
}
```

Result: 21.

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

Result: 36.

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

Result: 15.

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

Result: 9. (Ingot-4 refuses this program with `bcd-arith-unspecified`; N12. The
`u4` version, with `static accumulator: u4` and `delta: u4`, clamps at 15 and
runs on Ingot-4.)

---

## What Is NOT in Nib v1

These features are intentionally absent in v1. They may appear in future versions or
companion libraries.

| Feature          | Reason for exclusion                                         |
|------------------|--------------------------------------------------------------|
| Multiplication   | 4004 has no MUL instruction; software mul is expensive. Refused: `nib.E25-not-in-v1` |
| Division, remainder | 4004 has no DIV instruction. `/` and `%` refused: `nib.E25-not-in-v1`; a later version must follow N13 |
| While loops      | For loops with const bounds are sufficient for v1. Refused: `nib.E25-not-in-v1` |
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

Revision 0.2.0 is a specification change only. The table lists where the Rust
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
| S6 | N4 shifts | `<<` and `>>` are rejected by the LLVM backend (op not in its whitelist). | #21477 |
| S7 | N5 `bool` values | A `bool` return, static or argument produced from a comparison fails on LLVM and WASM. | #21478 |
| S8 | N1, N5 `bool` | `true` and `false` fail in expression position; `let b: bool = x > y` is rejected because comparisons are typed with the operand type. | #21479 |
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

Earlier plan table (phases 1 to 8 of the Python stack) is withdrawn from this
document; the work is tracked in GitHub Issues.

### Companion documents

* **NIB04** is superseded where it disagrees with this document, specifically
  `while`, `let mut` and `print` (see the banner at the top of NIB04).
* **ING02 section 7, corpus row B6** (`while` with a `u4` counter, nested
  `if`/`else`) tests a construct that is not in Nib v1 (D3, `nib.E25-not-in-v1`).
  It must be dropped, or rewritten as a constant-bound `for` loop with a nested
  `if`/`else`, in the PR that carries ING02. This document does not edit ING02.
  ING02 section 11.2's decisions on statics, `bcd` and ROM size are recorded in
  N12.

---

## Version History

| Version | Date       | Description                  |
|---------|------------|------------------------------|
| 0.1.0   | 2026-04-12 | Initial specification draft  |
| 0.2.0   | 2026-12-14 | Normative semantics (N1 to N14), refusal catalogue, corrected examples, RAM fixed at 128 bytes, `bcd` operators fixed, implementation status |
