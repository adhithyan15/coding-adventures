# HED00 - Heddle: a small data-parallel language, from pixel shaders to compute kernels

**Status:** Draft, **specification only**. No Heddle code exists. Every claim
about what fits, what runs or what is checked is a **plan**, except the
hand-written shaders of Appendix A, which were run on `ingotg1-isa`. Nothing
here is claimed `tested`, `checked` or `exhaustive` for Heddle itself.
**Issue:** adhithyan15/coding-adventures#22971 (the G1 shader language and its
IIR backend). Related: #22972 (implementation), #22974 (gate G-sw: every chip
ships a simulator and an IIR backend), #22579 (IIR validation and the feature
pause), epic #21023 (Ingot-G1).
**Parents:** [GPU00](GPU00-ingot-g1.md) (the chip and its instruction set),
[ING01](ING01-ingot-scaling-roadmap.md) section 2.3 (the GPU branch).
**Depends on (read first):** GPU00 section 2; [LANG01](LANG01-interpreter-ir.md)
and [LANG83](LANG83-iir-standard-operation-registry.md) (IIR and its ops);
[LANG106](LANG106-retire-compiler-ir-route.md) (IIR is the one compiler route);
[VER31](VER31-tiered-release-standard.md) section 4 (the claim words). Also
LANG107 (IIR validation, with LANG83 amendment A1, PR #22867) and LANG108 (IIR
as a universal target, PR #22889), **both unmerged** at the time of writing.
**Precedents followed:** [NIB00](NIB00-nib-language.md) (numbered normative
rules, a refusal catalogue, an independent reference interpreter) and GPU00
(worked mask tables, slice plan).
**Name:** **Heddle** (owner decision, 2026-12-25). A *heddle* is the part of a
loom that lifts chosen threads and leaves the others: exactly what a lane mask
does. No trademark search has been done.
**Verified against:** `origin/main` at `cb1f5a4e2bf` (2026-12-25).

---

## 0. The one-paragraph version

A Heddle **kernel** says what **one lane** does. It never says how many lanes
there are. A **launch** runs the kernel once for every point of a grid, and the
launch is where the parallelism comes from. This style is called SPMD (single
program, multiple data). For a pixel kernel the grid is the screen and the
result is a colour. Ingot-G1 runs four points at a time with one instruction
stream, and the compiler turns `if` into masks. The next GPU after G1 is a
**SIMT compute core** (future, no chip spec yet). The levels that target it add
real loops, grids, divergence and memory, and later groups and barriers.

```text
   source.heddle --parse--> AST --check--> typed AST ----> reference interpreter
                                              |                (the oracle)
                                              v
                                   IIR (one lane, scalar)
                                              |
                                   ingotg1-backend: lanegraph
                                   (select, registers, masks)
                                              |
                                              v
                                at most 16 bytes of Ingot-G1 code
                                              |
              the image is then checked in three places, strongest first:
                 (a) the ISA model, on all inputs
                 (b) the frame simulator, on chosen frames
                 (c) the netlist, on chosen frames
```

## 1. Ideas, before syntax

| Idea | Plain words |
|---|---|
| lane | one worker. It has its own registers and its own answer |
| kernel | the program every lane runs |
| launch | "run this kernel once for every point in this grid". For a pixel kernel, one launch draws one frame |
| varying | a value that may differ between points (`x`, `y`) |
| uniform | a value that is the same for every point of the launch (`frame`) |
| predication | every lane executes every instruction; a mask bit decides whose writes count |

`y` is varying in the language because it differs between points of a frame,
even though the four lanes of one G1 group receive it on the same wires (GPU00
section 2.1).

Words used later, defined once:

| Word | Meaning here |
|---|---|
| SIMT | "single instruction, multiple threads": the hardware style where many lanes, each programmed as if it were alone, share one instruction stream |
| warp | the set of lanes that share one instruction stream. On G1 it is the group of four lanes |
| atom | one primitive test the hardware can make: `a == b` or `a < b` |
| predicate | the condition under which something happens: a combination of atoms |
| select | a value that is one of two values depending on a condition, written `Select(cond, then, else)` |
| if-conversion | rewriting `if`/`else` into selects (or masked writes), so no jump remains |
| post-dominator | a point every path from a given branch must pass through. The *immediate* one is the first such point: where diverged lanes can join again |
| oracle | a second, independently written way to compute the right answer, used to judge the compiler |
| IIR | the repository's interpreter IR, the one compiler route (LANG01, LANG106) |

**Rule of independence (levels 0 and 1).** A kernel's result at a point depends
only on that point's inputs (and, from level 1, on global memory it is allowed
to read). The order in which points run is unspecified.

## 2. The levels

The ladder is pure pixel function, then real loops, grids, divergence and
memory, then shared memory and barriers, then matrix operations. Each level is
tied to the hardware that needs it (owner decision, 2026-12-25; the step after
level 0 was settled on 2026-12-26, O5 in section 8).

| Level | New idea | Target | Hardware it needs |
|---|---|---|---|
| **L0** | pure pixel function; `if` as masks. Slice H10 adds small literal loops, unrolled by the compiler | Ingot-G1 | exists in GPU00: the mask, `CMPEQ`/`CMPLT`, `MSET`/`MNOT`, `RDS`, `OUT` |
| **L1** (future) | real loops; kernels with ids over a grid; divergence with reconvergence; global memory | SIMT compute core | (proposal) external RAM, load/store, a program counter and a mask (divergence) stack of fixed depth, a per-lane trap |
| **L2** (future) | groups, shared memory, barriers | SIMT compute core with scratchpad and several warps per group | (proposal) per-group on-chip memory, a warp scheduler, a barrier counter |
| **T** (later) | tensor operators | matrix unit (#21938, #22973) | a systolic multiply-accumulate array and its sequencer |

**No chip sits between G1 and the SIMT core** (owner decision, 2026-12-26). G1
takes only loops that the compiler can unroll away within its 16 instructions.
A loop that has to survive into the hardware, divergence and memory all wait
for the SIMT core.

**Time is a budget too.** G1 has 16 instructions partly because the shader is
read from a 16-byte ROM, and also because a group has exactly 16 clocks before
the beam needs its pixels (GPU00 section 4.2). Unrolled loops spend the same
budget as any other code.

**Naming.** The SIMT compute core has no chip spec today. ING01 section 2.3
gives it the name "Ingot-G2". The L1, L2 and T rows state requirements for
future specs, not designs.

## 3. Level 0

Level 0 compiles to straight-line code per pixel: `if`/`else` becomes masked
moves, and there are no jumps. Until slice H10 the source has no loops at all;
H10 adds only literal loops that are unrolled away (section 3.5).

### 3.1 Examples

```text
// Golden S6: red on the left, blue on the right.
kernel split(x: u8, y: u8, frame: u8) -> colour {
    if x < 81 {
        return rgb(3, 0, 0);
    } else {
        return rgb(0, 0, 3);
    }
}
```

```text
// Golden S3: checkerboard.
kernel checker(x: u8, y: u8, frame: u8) -> colour {
    let tile: u8 = (x ^ y) & 2;
    if tile != 0 { return rgb(3, 3, 3); }
    return rgb(0, 0, 0);
}
```

### 3.2 Grammar

This is the sketch; the normative files will be `code/grammars/heddle/`.

```ebnf
program = kernel ;
kernel  = "kernel" NAME "(" params ")" "->" "colour" block ;
params  = "x" ":" "u8" "," "y" ":" "u8" "," "frame" ":" "u8" ;
block   = "{" { stmt } "}" ;
stmt    = "let" NAME ":" "u8" "=" expr ";"
        | NAME "=" expr ";"
        | ifstmt
        | "return" colexpr ";" ;
ifstmt  = "if" cond block [ "else" ( block | ifstmt ) ] ;
cond    = expr ;                      (* the type checker requires bool *)

expr    = or ;
or      = and { "||" and } ;
and     = cmp { "&&" cmp } ;
cmp     = bitor [ cmpop bitor ] ;     (* at most one: no chaining *)
cmpop   = "==" | "!=" | "<" | "<=" | ">" | ">=" ;
bitor   = bitxor { "|" bitxor } ;
bitxor  = bitand { "^" bitand } ;
bitand  = shift { "&" shift } ;
shift   = sum { ( "<<" | ">>" ) sum } ;
sum     = unary { ( "+" | "-" ) unary } ;
unary   = ( "~" | "!" ) unary | primary ;
primary = NUM | NAME | "(" expr ")" ;

colexpr = "rgb" "(" NUM "," NUM "," NUM ")" | "colour" "(" expr ")" ;

NUM     = "0" | nonzero { digit } | "0x" hexdigit { hexdigit } ;
NAME    = ( letter | "_" ) { letter | digit | "_" } ;   (* not a keyword *)
comment = "//" to the end of the line ;
```

Every binary operator except the comparisons associates to the left. Note that
the comparisons bind **more loosely** than `& ^ |`, as in Rust and unlike C:
`x & 1 == 0` means `(x & 1) == 0`. And `+ -` bind tighter than shifts:
`1 + 2 << 3` means `(1 + 2) << 3`, which is 24.

**Keywords.** Level 0 uses `kernel let if else return rgb colour u8 bool`.
These are **reserved now** for slice H10 and the later levels, so that an
early program cannot use them as names and be broken later: `for in while uniform varying
lane id extent barrier shared global launch mut u32`. Using one is refused with
`heddle.E07-level`.

### 3.3 Normative semantics

- **H1 types.** `u8` (0..255), `bool` (conditions only; it cannot be stored or
  compared at L0) and `colour` (0..63). `colour(e)` keeps the low six bits of
  `e`. `rgb(r,g,b)` takes literals 0..3 and is `16r + 4g + b`.
- **H2 arithmetic.** `+` and `-` wrap modulo 256. `& | ^ ~` are bitwise. `<<`
  and `>>` take a literal amount 0..7; `>>` is logical.
- **H3 comparison** is unsigned.
- **H4 evaluation** has no side effects and cannot trap. So `&&` and `||` need
  no short circuit, and a compiler may compute both arms of an `if`.
- **H5 variables.** Every `let` has an initialiser. A name is visible from the
  end of its declaration to the end of its block. A name MUST NOT be declared
  while a parameter or a visible variable has the same name (**no shadowing**).
  Two sibling blocks may each declare the same name. The parameters `x`, `y`
  and `frame` MUST NOT be assigned.
- **H6 return.** Every path ends in exactly one `return`, and no statement may
  follow one that returns on every path.
- **H7 meaning.** A kernel denotes a total function
  `(x, y, frame) -> colour` over all 2^24 inputs. On G1 the screen uses
  `x` 0..159 and `y` 0..239, but the function is defined, and checked, for all
  bytes.
- **H8 independence.** No level 0 construct observes another lane, the lane
  count or previous pixels.

### 3.4 Refusals

Every refusal is a **typed value**, never a panic and never only a string: one
enum variant per row, with typed fields, a stable id, a location (a source span,
or an IIR function, instruction and op) and a plain message. This follows
LANG107 section 2.13.

| Id | When |
|---|---|
| `heddle.E00-syntax` | a lexical or grammar error, including a chained comparison |
| `heddle.E01-literal-range` | a literal does not fit its type, or a shift amount is above 7 |
| `heddle.E02-type` | wrong type, for example storing a `bool` |
| `heddle.E03-undefined-name` | unknown name |
| `heddle.E05-missing-return` | a path does not return, or code follows a return |
| `heddle.E06-unsupported-op` | `*`, `/`, `%`, or a shift by a non-literal |
| `heddle.E07-level` | a construct or reserved word from a higher level |
| `heddle.E08-limits` | source too long or too deeply nested (limits fixed in slice H1) |
| `heddle.E09-assign-parameter` | assignment to `x`, `y` or `frame` |
| `heddle.E10-redeclared` | a declaration that would shadow or repeat a visible name |
| `heddle.E20-instruction-budget` | more than 16 instructions; reports the number the compiler's best attempt needed |
| `heddle.E21-register-budget` | no allocation in four registers was found within the allocator's search bound |
| `heddle.E22-graph-limit` | the `lanegraph` node ceiling was reached |
| `heddle.E30-signature` | IIR module or entry function does not have the pixel-kernel shape (section 4.2) |
| `heddle.E31-control-flow` | cycle, unknown or duplicate label, `ret` without a value, or a reachable block that falls off the end |
| `heddle.E32-op-outside-profile` | an op the profile does not list |
| `heddle.E33-type-hint` | a type hint the profile forbids, including a `bool` used anywhere but a conditional jump |
| `heddle.E34-unassigned-value` | a value is read that some path to it did not assign |
| `heddle.E35-operand` | a constant outside 0..255, or a shift amount that is not a constant 0..7 |
| `heddle.E36-verify` | `interpreter_ir::verify()` rejected the module (wraps its typed error) |
| `heddle.E40-miscompile-detected` | the per-compile check found a wrong or state-dependent output (section 6.2) |

`E04` is unused: an earlier draft gave it to "read before assignment", which the
grammar now makes impossible in source.

E20, E21 and E22 are *target* refusals: the program is valid Heddle and the
reference interpreter still runs it.

**The budget rule** (owner decision, 2026-12-25: going over is a hard refusal,
with no splitting into several passes):

- E20 counts the **final bytes**, after all peepholes.
- `END` is emitted only when fewer than 16 instructions are used. A shader of
  exactly 16 instructions has no `END`.
- `ShaderImage::new` is the last check: it refuses more than 16 bytes.
- "Needed" is what **this compiler** produced. It does not show that no shorter
  shader exists.
- The allocator is **deterministic** and its search is **bounded** by a fixed
  step count (never a clock). The same source therefore always gives the same
  bytes, or the same refusal.

### 3.5 Literal loops (planned, slice H10)

**Not part of the grammar or rules above.** H10 starts with a revision of this
spec; until then `for` is refused with `heddle.E07-level`. The form is
illustrative:

```text
for i in 0..4 { c = c + x; }
```

- Bounds are literals. Loops whose count is known only at run time wait for the
  SIMT core (section 5.1).
- Meaning: the unrolled program. Termination is therefore syntactic.
- On G1 the unrolled code faces the same 16-instruction budget, so only small
  loops fit. Going over is the usual typed budget refusal (E20).
- **Open (for the H10 revision): who unrolls.** The level 0 profile (section
  4.2) requires an acyclic graph. So either the front end unrolls before
  emitting IIR, or an IIR-to-IIR pass does, or a wider profile lets loops reach
  the back end, which unrolls them.

## 4. The IIR side

### 4.1 Decision

IIR holds **one lane's scalar program** (owner decision, 2026-12-25). There is
no GPU dialect of IIR and no second public IR: no vector types, mask values or
lane ops. Each GPU back end does its own vectorising.

The IIR slices of Heddle are **exempt from the IIR feature pause** (#22579,
2026-12-25). The exemption does not relax LANG107's rules: overflow traps unless
an explicit wrapping op is used, and every failure is a typed error.

### 4.2 The pixel-kernel profile (level 0)

A module is accepted by target `ingot-g1` when:

- it has exactly one function, the entry, with exactly the parameters
  `x: u8, y: u8, frame: u8` in this order, returning `u8` (the back end takes
  the low six bits);
- it has no calls, memory, globals, I/O or builtins;
- its control-flow graph is **acyclic**;
- every op is one of: `const`, `mov`, `int_add_wrap`, `int_sub_wrap`,
  `int_shl_wrap`, `and`, `or`, `xor`, `not`, `shr`, the six `cmp_*`, `jmp`,
  `jmp_if_true`, `jmp_if_false`, `label`, `ret`;
- a shift amount is a constant 0..7.

**Booleans follow one rule.** A `cmp_*` result carries the `bool` hint and may
feed **only** `jmp_if_true` or `jmp_if_false`. `and`, `or`, `xor` and `not`
take the `u8` hint only. The front end lowers `&&`, `||` and `!` to
**branches**. So `lanegraph` needs no boolean value node, and there is no
question of what `not` of a boolean stored in a byte would mean.

Anything else is a typed refusal (E30 to E35) naming the function, instruction
and op. Every instruction is profile-checked, including unreachable ones. The
back end runs `interpreter_ir::verify()` first once it exists (#22812), and does
not trust the front end.

`int_*_wrap` come from LANG83 amendment A1 (PR #22867) and LANG108 section 9.
Plain `add` must not be used: it traps after A1. With shift amounts limited to
constants 0..7 on `u8`, neither `int_shl_wrap` nor `shr` can trap, which keeps
H4 true. `shr` and unsigned `cmp_lt` give the right answers only because every
value stays in 0..255 (the narrow-range invariant, LANG83 amendment A2,
#22861, open). `and or xor not shl shr` are "Unregistered" in LANG83 today;
LANG107 has #22812 add their registry rows, and their use here is shared with
#22854. No op is specific to Heddle at level 0.

### 4.3 From IIR to `lanegraph`

`lanegraph` is a private value graph inside the back end. It is never
serialised.

```text
 Node = X | Y | F | Lane | Const(u8)
      | Add | Sub | And | Or | Xor | Shl1 | Shr1 | Not | Swap4
      | Select(cond, then, else)          cond = Eq(a,b) | Lt(a,b)
```

The walk is **if-conversion**. It works on basic blocks (runs of instructions
with one entry and one exit) and attaches a predicate to every edge between
them.

1. Split the function into basic blocks. A conditional jump has two edges, to
   its target and to the next instruction.
2. Check that the graph is acyclic (E31 if not).
3. Drop blocks that cannot be reached from the entry. Their edges do not count
   at any join.
4. Visit the remaining blocks in **topological order**, so every predecessor of
   a block is done before the block.
5. The entry's predicate is *true*. An edge's predicate is its block's
   predicate, `and` the jump's condition (negated on the other edge).
6. At a block with several incoming edges (a **join**), the block's predicate is
   the `or` of theirs, and each variable is merged with
   `Select(p1, v1, Select(p2, v2, ... vn))` over the incoming edges. Exactly one
   incoming predicate holds whenever the block runs, so the order of the edges
   does not change the meaning. Early `return`s can make joins with many
   predecessors and compound predicates.
7. A variable that some incoming edge did not assign is marked *unassigned*
   after the merge. Reading it is E34; never reading it is fine.
8. Every `ret` adds its predicate and value to a virtual exit block, merged the
   same way. That merged value is the kernel's result. A reachable block that
   reaches the end of the function without `ret` or `jmp` is E31.

A `Select` condition is a single atom, so compound predicates are expanded when
the `Select` is built:

```text
   Select(p and q, a, b)  =  Select(p, Select(q, a, b), b)
   Select(p or  q, a, b)  =  Select(p, a, Select(q, a, b))
   Select(not p,   a, b)  =  Select(p, b, a)
```

`a > b`, `a >= b`, `a <= b` and `a != b` become `Eq` or `Lt` by swapping
operands or branches. `Select(c, v, v)` is `v`. Nodes are shared (hash-consed)
and the expansion is memoised, and the graph has a **fixed node ceiling** (E22),
so a hostile module gets a refusal, never an exponential hang.

Two rewrites recognise hardware instructions. `(a << 4) | (a >> 4)` becomes
`Swap4`. `x & (L - 1)` becomes `Lane`, where `L` is the **target's** lane count:
`x & 3` on G1, `x & 1` on the two-lane fallback G1-2L (GPU00 section 1.3).

### 4.4 Instruction selection

* **Registers.** Four, and no spill memory. `Const` and input nodes may be
  recomputed (`LDI`, `RDS`) instead of kept. `rd <- rd OP rs` needs a copy when
  `rd` is still live.
* **Constants.** 0..15: one instruction. `k << 4`: two. `~k` for `k` in 0..15:
  two. Otherwise four instructions and a spare register.
* **Shifts** by `n` are `n` single shifts, or a nibble swap with a mask when
  that is shorter. For example `x << 4` is `LDI s,15 ; AND r,s ; SWP r`
  (three instructions, against four shifts).

### 4.5 Masks in four registers

The G1 mask is one bit per lane. `CMPEQ`/`CMPLT` AND their result into it,
`MSET` sets it, `MNOT` inverts it, and it cannot be read (GPU00 section 2.4).

#### The decision list

`Select` trees are lowered as a **decision list**: a sequence of "under this
predicate, write this value". For a result register `r`:

```text
   lower(P, if a then f1 else f0) =  lower(P, f0)  ;  lower(P and a, f1)
   lower(P, v)                    =  MSET ; CMP each atom of P ; MOV r, v
```

For the final result, `MOV r, v` is `OUT`. `P` is always a conjunction of
**positive** atoms, so no `else` and no divergence stack are needed: a later,
narrower write overrides an earlier, wider one. Nesting works at any depth,
because `CMP` only narrows the mask. An `||` becomes two entries with the same
value. Entries cannot be merged just because their values match: the mask can
only AND.

`MSET` is omitted when the mask is already full (at slot 0, or with no `CMP`
since the last `MSET`).

**Negated atoms.** For a constant `k >= 1`, `not (a < k)` is the positive atom
`(k - 1) < a`. This lets the compiler choose which arm is the default.

#### Where operands may be computed

GPU00 section 2.5 refuses a shader that reads a register which some lane may
not have written. The compiler keeps to two rules, so its output passes
`ingotg1_isa::validate`:

- **(a)** A register may be read only if it was written under the **full mask**
  at least once in this group.
- **(b)** Once so defined, it may be overwritten under a partial mask, and read
  under that same mask or a narrower one. After the next `MSET` (or `MNOT`) the
  compiler MUST treat it as **clobbered**: some lanes hold the new value and
  some the old one.

Rule (b) is why register pressure is lower than the formula suggests: an inner
operand can be loaded *after* the outer `CMP`, into a register that has already
served its purpose. Rule (a) is the trap (Appendix A, cases H and I):

```text
   refused:   ... CMPLT r0,r1 ; LDI r2,12 ; OUT r2 ...
              r2 is first written under a partial mask, then read
              validate: ReadBeforeDefine at slot 7, r2                 (9 bytes)

   accepted:  ... LDI r2,0 ; CMPLT r0,r1 ; LDI r2,12 ; OUT r2 ...
              r2 is defined under the full mask first                 (10 bytes)
```

#### Sharing a mask prefix

`lower(P and a, f1)` may continue from the mask left by `P` instead of repeating
`MSET` and all of `P`'s atoms, **provided the mask is exactly `P` at that
point**, that is, nothing emitted since has narrowed it further. (If `f0` had
its own tests, the mask is narrower than `P`, and the only way back is `MSET`.)

#### A worked nested example

```text
   if x < 96 {
       if y < 8 { return rgb(3, 0, 0); }      // red    48
       return rgb(0, 3, 0);                   // green  12
   }
   return rgb(0, 0, 3);                       // blue    3
```

The list is: blue for everyone; green under `x < 96`; red under
`x < 96 and y < 8`. With the prefix shared it takes **14 bytes**; written out
literally, with `MSET` and both atoms again for the last entry, it takes
**16** (Appendix A, cases C and D).

The table shows four sample lanes. They are taken from different groups and
lines, because `x = 96` is a group boundary. (Golden S6 shows lanes of *one*
group diverging; GPU00 section 2.4.)

| Slot | Instruction | (95,7) | (95,8) | (96,7) | (96,8) | Note |
|---:|---|---|---|---|---|---|
| 0 | `LDI r3,3` | r3=3 | r3=3 | r3=3 | r3=3 | |
| 1 | `OUT r3` | c=3 | c=3 | c=3 | c=3 | default: blue |
| 2 | `RDS r0,X` | r0=95 | r0=95 | r0=96 | r0=96 | |
| 3 | `LDI r1,6` | r1=6 | r1=6 | r1=6 | r1=6 | |
| 4 | `SWP r1` | r1=96 | r1=96 | r1=96 | r1=96 | |
| 5 | `LDI r2,12` | r2=12 | r2=12 | r2=12 | r2=12 | green, defined under the full mask |
| 6 | `CMPLT r0,r1` | m=1 | m=1 | m=0 | m=0 | `x < 96` |
| 7 | `OUT r2` | c=12 | c=12 | c=3 | c=3 | |
| 8 | `RDS r0,Y` | r0=7 | r0=8 | r0=96 | r0=96 | rule (b): r0 is reused under the mask |
| 9 | `LDI r1,8` | r1=8 | r1=8 | r1=96 | r1=96 | |
| 10 | `CMPLT r0,r1` | m=1 | m=0 | m=0 | m=0 | `and y < 8` |
| 11 | `SWP r3` | r3=48 | r3=3 | r3=3 | r3=3 | 3 swapped is 48 |
| 12 | `OUT r3` | c=48 | c=12 | c=3 | c=3 | red, only where both held |
| 13 | `END` | **red** | **green** | **blue** | **blue** | |

#### The `MNOT` peephole, and when it is wrong

`CMP ; OUT a ; MNOT ; OUT b` is a shorter two-way choice. It is correct **only
when the enclosing predicate is empty**: the `Select` is outermost, and no `CMP`
other than its own atoms has run since the last `MSET`. Inside an outer `if A`,
`MNOT` gives `not (A and B)`, which switches the lanes where `A` is false back
**on**.

Counterexample (Appendix A, case B): the nested example above, using `MNOT` for
the inner `if`. It is 15 bytes, it **passes `validate`**, and it is wrong: at
`x = 96, y = 0` the colour should be 3 (blue) and is 12 (green). Only the
comparison on all inputs catches it. This shader is a required negative test.

The compiler's other peephole candidates, choosing the default arm with negated
atoms and sharing prefixes, follow the rules above.

#### Saving a predicate in a register

A predicate can be **materialised** as 0 or 1 (`LDI r,0 ; CMP... ; LDI r,1`)
and restored later with `MSET ; LDI s,1 ; CMPEQ r,s` (Appendix A, case E). This
is the only "mask stack" G1 allows. It costs a register, so it is used only when
it is shorter.

#### Worked trace for golden S6

Written by hand, not compiler output (Appendix A, case A):

```text
   RDS r0,X                                        ; x
   LDI r1,5 ; SWP r1 ; LDI r2,1 ; OR r1,r2         ; 81
   LDI r2,3 ; OUT r2                               ; default: blue
   SWP r2                                          ; 48 = red
   CMPLT r0,r1 ; OUT r2                            ; x < 81
   END                                             ; 11 bytes
```

## 5. Higher levels

**Everything in this section is an illustration, not a decision**, and all of
it is **future**. The one thing decided is where it runs: the SIMT compute
core, the next GPU after G1 (O5, section 8). The syntax, the op names, the
`Kernel` feature tag, `u32` ids and the integer widths show what a level might
look like. A future SIMT-core chip spec defines the hardware, and each level
needs its own revision of this spec, before any code.

### 5.1 L1: the SIMT core (real loops, divergence, memory)

```text
kernel add(out: global mut [u8], a: global [u8], b: global [u8]) {
    let i: u32 = id(0);
    if i < len(out) { out[i] = a[i] + b[i]; }
}
// host: launch add over (1024)
```

- Real loops: the loop survives into the hardware as a backward jump, and the
  trip count may be known only at run time.
- `id(d)`, `extent(d)` for `d` in 0..2. The grid replaces `x, y, frame`.
- `if` and loops may diverge. Lanes reconverge at the immediate post-dominator.
  The hardware keeps a divergence stack of (mask, resume address) of a fixed
  depth; deeper nesting is refused at compile time.
- Buffers are bounds-checked in the reference semantics; out of range is a typed
  trap. No pointer arithmetic. Two points writing one location, or one writing
  what another reads, is a **race**, which the reference interpreter detects and
  reports as an error.
- IIR, if done as experimental registry rows with a feature tag such as
  `Kernel`: `kernel_id`, `kernel_extent`, `gmem_load`, `gmem_store`, with kernel
  entries and buffer parameters marked in the module manifest (LANG108 section
  4.1). Every other back end would refuse them with a typed error.
- **Open:** what a *target* does on a race and on an out-of-bounds access (the
  hardware cannot detect a race for free), and the termination rule for loops
  whose trip count varies between lanes.
- **Verification.** The exhaustive comparison of section 6 ends at level 0
  (including H10's literal loops). From L1 the inputs include memory, so L1
  needs its own verification plan.

### 5.2 L2: groups, shared memory, barriers

- `group_id`, `local_id`, `shared` arrays of fixed size, `barrier()`.
- `barrier()` must be reached by every lane of the group or by none; at L2 it is
  refused inside varying control flow (a syntactic rule: simple and teachable).
- Meaning: run each lane of a group up to the next barrier, in any order; then
  all continue. A program with no races gives the same result for every order.
- With one warp per group, lanes move in lock-step and `barrier()` does
  nothing. L2 is only worth building on hardware with **several warps per
  group**.
- IIR: something like `smem_load`, `smem_store`, `group_barrier`.

### 5.3 T: tensor operators

`dot`, `matmul`, element-wise maps and reductions over fixed shapes, with
integer semantics stated exactly (for example int8 by int8 into an int32
accumulator). These are not lane code: they lower to the matrix unit's command
list. Reuse `matrix-ir` (MX01) if its types can be extended; it has `F32`, `U8`
and `I32` today. To be decided in #22973.

## 6. Verification

### 6.1 Independent pieces

| Piece | Crate (proposed) | Shares no evaluator code with |
|---|---|---|
| Oracle: interpret the typed AST | `heddle-semantics` | the compiler |
| Front end | `heddle-lexer`, `-parser`, `-type-checker`, `heddle-iir-compiler` | the oracle's evaluator |
| Back end | `ingotg1-backend` | both |
| ISA model | `ingotg1-isa` (exists) | all of the above |

The parser and type checker are shared by the oracle and the compiler, so a bug
there would fool both. Two rules limit that:

- the type checker **only annotates**. It never rewrites, desugars or folds;
- slice H1 has a precedence and associativity test set with **hand-computed**
  values for each adjacent pair of operator levels (for example `x & 1 == 0`
  and `1 + 2 << 3`). The eight goldens, which are fully parenthesised, do not
  exercise precedence.

The goldens also have hand-written closed forms in `ingotg1_isa::reference`,
which share nothing with any Heddle crate.

### 6.2 Per-compile checks

1. `validate` (define-before-use) and the budget.
2. **All inputs.** Run the image on the ISA model for every `(x, y, frame)` in
   `u8^3` (on G1, groups `g` = 0..63 of four lanes; on G1-2L, 128 groups of two)
   and compare with the oracle. This is done from **K stated initial states**:
   registers and colour are filled with fixed garbage patterns, listed in the
   report.
3. **Taint run.** K patterns are samples. To cover all initial states, run again
   with the initial registers and colour marked *tainted*. A write copies the
   taint of what it reads; a `CMP` under an active or tainted mask taints the
   mask if an operand or the mask is tainted; a write under a tainted mask
   taints its destination; `MSET` cleans the mask. The colour MUST be untainted
   on every input. A taint refusal can be a false alarm (`XOR r0,r0` of a
   tainted register is flagged); that is a safe direction to be wrong in.
4. The first mismatch or tainted output is a typed
   `heddle.E40-miscompile-detected` (with `x, y, frame`, expected and got) and
   **no image is written**.

**Skipping a dimension.** The `frame` sweep (or the `y` sweep) may be replaced
by one value only when **both** sides are independent of it: the image has no
`RDS F` (or `RDS Y`) before `END`, **and** the source never names `frame` (or
`y`). The image alone is not enough: a compiler that wrongly dropped `frame`
would produce exactly such an image.

**Cost.** 4.19 million group runs per initial state. Measured on hand-written
shaders (Appendix A): about 2 s per shader per initial state single-threaded in
release, and 10 to 12 s in the debug profile. The oracle adds 16.7 million tree
walks. That is cheap per compile and not cheap inside a debug `cargo test` over
many random graphs.

A later option replaces items 2 and 3's treatment of initial state with a SAT
miter with *free* initial state (`hw-proof` plus `drat-check`).

### 6.3 Frame and netlist

- Frame simulator (#22970): pixel-exact against the oracle image and, for the
  goldens, against GPU00 section 8's closed forms, at frames 0, 1 and 255.
- Netlist (`ingotg1-netlist`, `ingotg1-render`, #21669, #21674): the same
  comparison at the output pins.

### 6.4 Claims and rungs (VER31)

The claim words are those of VER31 section 4. "Check" in the ordinary sense
(sections 3 and 6.2) is not the `checked` rung.

| Claim | Evidence | Rung we may state |
|---|---|---|
| This image computes this kernel on the ISA model, for every `(x, y, frame)` | all 2^24 inputs, from K stated initial states; independence from stale state relies on `validate` (and on the taint run), which are themselves only tested code | `tested`. VER31's `exhaustive` needs a report that states `domain: full`, which no report emits today |
| The same with the SAT miter over free initial state | certificate | at most `checked` |
| The netlist lane matches the ISA model | GPU00 slices G1-09 and G1-10 | planned; not done |
| Frames from the netlist | simulation of chosen frames | `tested` |

A result about an ISA-level image says nothing about VGA signals or timing.

## 7. Slice plan

Rust only, one PR each. H0 to H5 do not touch IIR.

| # | Slice | Acceptance | Needs |
|---|---|---|---|
| H0 | This spec, with the owner's answers | merged | - |
| H1 | Grammar, lexer, parser, type checker | goldens parse; every front-end refusal (E00 to E10) has a test; the precedence set of 6.1 passes; hostile input never panics; over 95% coverage | H0 |
| H2 | `heddle-semantics` and golden sources | S1-S6, T1, T2 equal the closed forms on all 2^24 inputs | H1 |
| H3a | `lanegraph`, its evaluator and straight-line code generation | random graphs without `Select`: ISA result equals graph evaluation; output passes `validate`; E20, E21, E22 are typed; same input gives same bytes | H0 |
| H3b | `Select` and the decision list | the same on random graphs with `Select`; fixtures for Appendix A cases B (rejected by comparison), H (rejected by `validate`) and I | H3a |
| H4 | Per-compile checker (6.2) | mutated images of the hand-assembled goldens in `ingotg1_isa::reference` are rejected with a replayable input; dependence on initial state is caught | H2 |
| H5 | Peepholes and fit study | each golden's hand-built `lanegraph` compiles to at most 16 bytes and passes H4, or the gap is recorded and the compiler or spec is changed; case B still rejected | H3b, H4 |
| H6 | `heddle-iir-compiler` | `vm-core` agrees with `heddle-semantics` on goldens and random programs | H2; #22867 merged; then the wrap ops in the registry and `vm-core` (LANG108 delivery slice 4, blocked on #22814); then the bitwise ops registered |
| H7 | IIR pixel-kernel profile into `lanegraph` | goldens written as **hand-built `IIRModule`s** compile to images equal to the closed forms on all inputs; every non-profile module is refused with a typed error | H3b; #22812 |
| H8 | `lang-aot` target `ingot-g1` and CLI | source file in, per-compile-checked image out, or a typed refusal; capability-limited | H4, H6, H7 |
| H9 | Frame and netlist comparison | pixel-exact at frames 0, 1, 255 | H8, #22970, #21669, #21674 |
| H10 | Level 0 literal loops (section 3.5: spec revision, then unrolling) | loop programs match the oracle; budget refusals typed | H8 |

Cost rule for H3a and H3b: random-graph tests run in release, or on a reduced
input domain; the full 2^24 comparison is kept for the goldens.

**Note on H6 and H7.** #22867 is a specification PR: merging it gives the wrap
ops names, not implementations. H7 does not need `vm-core`, so it can use A1's
op names before they are implemented. `verify()` refuses ops the registry does
not list; if #22812 lands before the wrap rows, H7 declares those ops to it as
extension ops, and removes the declaration when they are registered.

Later, specs only: the SIMT core (the next GPU after G1) and the kernel
reference semantics (L1, L2); tensor operators (inside #22973).

## 8. Decisions and open questions

### 8.1 Decided by the owner

Decided 2026-12-25 (recorded on #22971 and #22579):

| # | Question | Decision |
|---|---|---|
| O1 | Are Heddle's IIR slices exempt from the IIR feature pause? | **Yes.** LANG107's rules still apply |
| O2 | A new language, or a Nib subset (#22971)? | **A new language**, SPMD: you write one lane, the launch supplies the parallelism |
| O3 | What does IIR hold on a GPU? | **Scalar per-lane code.** No GPU dialect, no second public IR |
| O4 | Name | **Heddle** |
| O6 | A shader over 16 instructions | **Hard refusal**, no multi-pass |

Also decided: level 0 targets Ingot-G1 with straight-line code, `if`/`else` as
masked moves and no loops in the hardware code; the higher levels follow the
ladder of section 2.

Decided 2026-12-26:

| # | Question | Decision |
|---|---|---|
| O5 | Does a loop-only chip sit between G1 and the SIMT core? | **No.** The next GPU after G1 is the **SIMT compute core**. G1 accepts only small literal loops that the compiler can unroll within the 16-instruction budget (slice H10); real loops, divergence and memory wait for the SIMT core. ING01 needs no amendment for this |

### 8.2 Open

| # | Question | When it must be answered |
|---|---|---|
| O5 | *Resolved 2026-12-26:* no loop-only chip (section 8.1) | - |
| - | Who unrolls literal loops (section 3.5) | the H10 revision |
| - | What a target does on a race and on an out-of-bounds access (section 5.1) | the L1 revision |

## 9. Non-goals

No rasteriser, textures or floats; no multiply or divide at L0; no
compatibility with any vendor's language; no explicit SIMD vectors or shuffles;
no dynamic allocation; no recursion or indirect calls in kernels; no performance
claims.

## Appendix A: hand-written shaders run on `ingotg1-isa`

These were written by hand for the review of this spec and run on the
`ingotg1-isa` crate from `main` at `9009bf8c17a`, comparing with a closed form on
all 64 groups x 256 `y` x 256 `frame` x 4 lanes. Cases A to G used three
garbage initial states, H and I one. The harness is **not** committed; slices
H3b and H4 turn these cases into tests.

"Nested" is the program of the worked example in section 4.5.

| Case | Shader | Bytes | `validate` | Result |
|---|---|---:|---|---|
| A | The S6 trace of section 4.5 | 11 | ok | 0 mismatches |
| B | Nested, with `MNOT` used for the inner `if` | 15 | **ok** | **wrong**: at x=96, y=0 expected 3, got 12 |
| C | Nested as a decision list, sharing the mask prefix | 14 | ok | 0 mismatches |
| D | Nested as a decision list, `MSET` and all atoms per entry | 16 | ok | 0 mismatches |
| E | A predicate materialised as 0/1, then restored with `CMPEQ` | 14 | ok | 0 mismatches |
| F | An `\|\|` of two tests as two list entries | 14 | ok | 0 mismatches |
| G | 16 instructions with no `END` | 16 | ok | 0 mismatches |
| H | A temporary first written under a partial mask, then read | 9 | `ReadBeforeDefine` (slot 7, `r2`) | refused |
| I | The same with the temporary defined under the full mask first | 10 | ok | 0 mismatches |
| J | 17 instructions | - | - | assembler refuses: over the budget of 16 |

The bytes of the four cases the text relies on:

```text
 B: LDI r3,3 ; OUT r3 ; RDS r0,X ; LDI r1,6 ; SWP r1 ; RDS r2,Y ; CMPLT r0,r1 ; LDI r1,8 ;
    CMPLT r2,r1 ; SWP r3 ; OUT r3 ; MNOT ; LDI r3,12 ; OUT r3 ; END
 C: LDI r3,3 ; OUT r3 ; RDS r0,X ; LDI r1,6 ; SWP r1 ; LDI r2,12 ; CMPLT r0,r1 ; OUT r2 ;
    RDS r0,Y ; LDI r1,8 ; CMPLT r0,r1 ; SWP r3 ; OUT r3 ; END
 H: LDI r3,3 ; OUT r3 ; RDS r0,X ; LDI r1,6 ; SWP r1 ; CMPLT r0,r1 ; LDI r2,12 ; OUT r2 ; END
 I: LDI r3,3 ; OUT r3 ; RDS r0,X ; LDI r1,6 ; SWP r1 ; LDI r2,0 ; CMPLT r0,r1 ; LDI r2,12 ;
    OUT r2 ; END
```
