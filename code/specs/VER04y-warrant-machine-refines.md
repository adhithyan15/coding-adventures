# VER04y — Warrant `machine` and `refines` (transition-system profile, W2)

**Status:** specification only (slice 1 of #20811). No implementation exists.
**Revision.** 2026-12-15: design review applied (owner decisions Q1 to Q8 in
section 1, the generalised `hw-proof` driver in 7.2, the W0820 and W0821 split,
canonical leaf paths, the amendments of section 16).
It is the normative text for GitHub issue #20811, "Warrant: transition-system
profile and refinement claims", the second of the three Warrant features that
ING00 section 5 says the Ingot chip family needs (`Bits<N>` is the first,
VER04w; the netlist binding is the third, #20812). It also carries what VER04w
called "slice 6": records and tuples of `Bits<N>`, moved here by agreement
(section 3).

Line numbers and crate facts below were read from `origin/main` at `955db6f501c`
(2026-12-15) and from the branch `origin/claude/w1-bits-bitblast` (PR #21591,
the `warrant-bitblast` crate, in flight). They are pointers, not promises: a
slice that finds one moved updates it in its own PR. A claim about what a crate
does is "from reading" unless a test is named.

**Words.** This document says **`checked`** for a result whose SAT refutation
was replayed by our own `drat-check`, and **`exhaustive`** for an enumeration of
a whole finite domain. It never says "proved" (that word is reserved for the
`kernel` method of VER18, which does not exist) and it never says "verified".
Nothing here reaches a rung above `checked`.

## 0. Why this exists

Today the Ingot-4 chip is checked against a **Rust** ISA model:
`ingot4-proofs/src/cpu_spec.rs` wraps `ingot4_isa::Isa` as an
`hw_proof::Machine` and `hw-proof` checks that one or two clocks of the netlist
equal one step of it (VER18 5.6, 12.4.2). The assumption catalogue says so out
loud: `gate.isa-model.rust-not-warrant` ("the specification machine in these
claims is a Rust model (interim, #20805), not a Warrant `machine`"). The Warrant
language cannot yet **write** that claim, because it has no way to say "a state
machine", no aggregate of bit vectors to be its state, and no claim that one
machine refines another.

This document adds exactly three things, all opt-in and all Rust-lane-only:

```text
   records and tuples of Bits<N>      the SHAPE of a machine state   (section 3)
   machine                            a state, an input, init, step  (section 4)
   refines                            "K clocks of IMPL = one step of SPEC" (sections 5, 6)
```

and a path that discharges a `refines` claim through the bit-blaster and
`hw-proof`, to the rung `checked` (section 7). The Done-when of #20811 is "the
Ingot-4 top claim can be written in Warrant"; section 11 writes it.

What this is **not**: not a proof kernel, not a new SAT engine, not a netlist
reader (that is #20812), not a way to run anything outside the Rust lane.

### 0.1 Reading order and the vocabulary in one table

| Term | Meaning here | Where it comes from |
|---|---|---|
| **state**, **input** | a record or tuple of `Bool` and `Bits<N>` values | section 3 |
| **machine** | `init`, `step`, optional `inv`, optional `out`, over a state and an input type | section 4 |
| **step** | `step(s, i) -> s'`, one clock | VER18 3.5 (`d(s, i)`) |
| **invariant** `Inv` | a predicate on states that is inductive under `step` | VER18 5.5 |
| **boundary** | the impl states at which an instruction starts and ends | VER18 5.6 `Boundary` |
| **abs** | pure wiring from an impl state to a spec state | VER18 5.6 `abs`; VER33b `embed` |
| **steps** `K` | the largest number of impl clocks one spec step may take | VER18 5.6 `K` |
| **done_k** | the spec's statement that the instruction completed after `k` clocks | VER18 5.6 |
| **square** | the commuting square: `abs(run(s)) = step_spec(abs(s), e)` | VER18 5.6 (c) |
| **checked** | SAT refutation replayed by `drat-check` | VER18 2.1, 2.4 |

## 1. Decisions of record

Each is a choice this document makes, with the reason, so that a reviewer can
overturn one without rereading the rest. Items 13 to 20 are the **owner
decisions of 2026-12-15** that closed the open questions of the first draft;
they replace those questions.

1. **A second profile, `profile machine`, that adds exactly two declarations:
   `machine` and `refines`.** The header is `warrant ingot4_isa v1 profile
   machine`. It admits everything `profile hardware` admits (VER04w) and
   nothing else new. A hardware document with no `machine` keeps its exact
   VER04w meaning and corpus.
2. **`machine` and `refines` are contextual, not new tokens.** The parser
   already hand-recognises declaration heads by their word (`record` is
   `Some(LayoutTokenKind::Word("record"))`, `parser.rs:1504`). The shared
   `code/grammars/warrant/warrant.grammar` is **not** edited, so the `.tokens`
   hash and the syntax corpus of both TypeScript lanes do not move
   (VER04w 16.1 records the cost of the alternative). The words are reserved
   only inside a `profile machine` document (the VER04w 3.6 pattern).
3. **A machine is a declaration that names existing models** (VER04w 15). It
   adds no expression form: `init`, `step`, `inv`, `out` are ordinary pure
   models, so everything already specified for evaluation and bit-blasting
   applies unchanged.
4. **`refines` keeps VER18 5.6's ingredients, not just five arguments.** The
   issue sketches `refines(impl, spec, abs, inv, steps)`. VER18 5.6 adds
   `Boundary`, `ext`, `done_k` and the **mandatory observation of every output
   the core drives**, because without them a refinement is "correct given
   supplied inputs" and nothing more. They are rows of the claim; for
   `steps 1` with no `out` they all have defaults, so the five-argument form is
   the whole claim in the simple case (section 5.1).
5. **Outputs are Moore.** `out(s)` reads the state only, never the input of the
   same clock. This makes VER18's rule "an address observation may not read
   that clock's data input" true by construction, with no cone check. Outputs
   that must read the same clock's input (the Ingot-4 `dbg` peek) are not
   expressible and are outside the claim, exactly as `ignore_output` leaves them
   in `cpu_spec.rs`. Mealy outputs are deferred to #20812 (decision 18).
6. **`abs` is wiring.** Projections, `extract`, `concat`, `bit`, record and
   tuple construction. No arithmetic, no `if`, no constant (VER18 5.6:
   "no inversion, no arithmetic"). A specification written the same way as the
   implementation would otherwise agree on a shared mistake.
7. **Every impl state bit is accounted for.** A bit that `abs` does not read
   must be listed `control`. A silently dropped flip-flop is refused
   (VER18 5.6, completeness).
8. **No `Env`.** There is no assumption row over inputs. Every input of every
   clock is free. VER18 5.6 spends a page showing that any assumption over an
   input can silently remove memory contents; v1 removes the temptation. A
   later need is a new row with its own cone rules, not an edit here.
9. **One discharge path: bit-blast, then a generalised `hw-proof` refine
   driver.** The driver is netlist-bound today, so it is generalised first
   (section 7.2, slice 6a). The evaluator is the second witness, never the
   first.
10. **Records and tuples of `Bits<N>` are VER04w slice 6, specified here and
    admitted in `profile hardware`** (and so in `profile machine`), together
    with `set`. VER04w on `main` still lists slice 6 under #20810
    (`VER04w:1297`); the move is recorded in PR #21591's text, and this
    document therefore does not edit VER04w (amendments: section 16).
11. **The Ingot-4 machine is written at `W = 12` only** (VER04w 15.3). A
    narrower PC is another document, not a parameter.
12. **`W0814` to `W0821`.** `W0814` to `W0819` are the block VER04w 4.4
    reserved; this document also takes `W0820` and `W0821`, which extends that
    block (section 8, amendment in section 16).
13. **Published `refines`** (owner Q1). VER29 gains a second lookup at
    `code/specs/hardware/<package>.warrant`, keyed on `refines <claim>:`; it is
    an error if both locations define the package; the reader is existence-only
    so `vos-link` need not accept the profile. The contract id
    `contract.ingot4-isa.step` stays **open** until #20812 binds the netlist
    (section 12.1).
14. **Generalise, do not fake** (owner Q3). The `hw-proof` refine driver is
    generalised over a transition-system input in its own slice (6a), with every
    committed Ingot-4 receipt byte-identical; slice 6b is the `warrant-machine`
    glue. There is no second Bad-builder and no fake netlist.
15. **Diagnostics split** (owner Q4). `W0819` is inconclusive only (budget,
    solver `Unknown`); `W0820` is a vacuous or controls-dead claim; `W0821` is
    a tool fault.
16. **No arrays, per-field mux style** (owner Q5). A fixed-size array or
    `select` is deferred. Models are written one per next-state field, in the
    style of `ingot4-isa/src/step.rs:17-27`, so the lowering depth stays under
    64 (section 9, slice 7 acceptance).
17. **Mealy outputs are deferred to #20812** (owner Q6). The label says the
    outputs are the implementation's own declared `out` and that `dbg` is
    uncovered.
18. **One follow-up PR** after #21591 merges carries the VER04w pointer and the
    real amendments of section 16 (owner Q7).
19. **`bounded(N)` is not specified** (owner Q8); the `bmc` row stays reserved.
20. **Nothing here makes a contract id `checked`.** With a Warrant impl the
    claim is a statement about two Warrant machines and nothing about a
    netlist (section 7.5).

## 2. The profile header and the lane gate

```text
warrant ingot4_isa v1 profile machine
```

`profile machine` requires `v1` (as `profile hardware` does, VER04w section 2)
and implies everything `profile hardware` admits. The set of profile names is
now `algorithm`, `hardware`, `machine`.

| Situation | Code |
|---|---|
| `machine` or `refines` declaration in a document whose profile is not `machine` | **W0814** "construct needs `profile machine`" |
| a model, binding, constructor, record or type named `machine` or `refines` in a `profile machine` document (the VER04w 3.6 reserved-name rule) | **W0814** "name reserved by the machine profile" |
| a model, binding or type named `set` in a hardware or machine document | **W0810** (VER04w 3.6; `set` joins the five reserved names; it belongs to `profile hardware`, not to `machine`) |
| any `profile machine` document in a lane that is not the Rust hardware lane | **W0809** (below) |
| `profile machine` with a `version` other than `v1` | **W0801** (the existing "profile on a v0 document") |

**The lane gate is VER04w section 9, extended, not duplicated.** Every entry
point that returns W0809 for `profile hardware` returns it for `profile
machine`, with the sentence

```text
W0809 unsupported in this lane: this document uses the `machine` profile, which only the Rust lane implements (lane: <lane-id>)
```

The Rust ordinary entries (`parse_document`, `check_warrant`, `Evaluator::new`,
the L0, evidence and corpus generators, `warrant-corpus-gen`) refuse. **The
`_hardware` entries accept `Profile::Hardware` and `Profile::Machine` by reading
`file.profile`; no parameter is added.** `machine` and `refines` are new
`Declaration` variants, not `WarrantFile` fields, so the v0 pins do not move
(`v0_compat.rs:216` hashes `file.declarations`, and a v0 or algorithm document
has none of the new variants). The `realizes` binding follows VER04w 9.3 by the family: `validate_realizations`
refuses any offered `profile machine` module, named by a realization or not, with
W0809 (lane `realizes-binding`), exactly as it does a hardware one. (As built in slice 2:
the check reads `is_hardware_family()`, and the sentence names `machine`.) The TypeScript
lanes and the Python oracle refuse the header
(`UnsupportedProfile` / "the only profile is `algorithm`"); making that text say
"unsupported in this lane" is the follow-up **#21391**, which already covers
`hardware` and now covers `machine` too. **The gate lands in the same PR as the
parser change** (VER04w 9.3, ordering rule): slice 2 of section 13 carries both.

A `profile machine` document is never a corpus source, a binding or a harness:
the W0810 list of VER04w 4.3 (`op`, `inout`, `fresh`, `vectors`, `ensures`,
`driver`, `input`, `bound`, `labels`, `F32`, `F64`) applies unchanged.

## 3. Records and tuples of `Bits<N>` (VER04w slice 6, in `profile hardware`)

### 3.1 What exists and what this adds

WX-A (VER04j section 4) already gives the Rust lane records, tuples, projection,
structural equality and `EvalValue::{Tuple, Con}` (`codegen.rs:334-343`). VER04w
4.3 admits `record` declarations in a hardware document. What does **not** exist
is any rule that says an aggregate of `Bits` is a legal *hardware value* in `profile hardware` (and therefore in `profile machine`, which admits it): the
checker has no profile rule for it, the bit-blaster refuses it (VER04w 8.4: only
`Bool` and `Bits<N>` are blastable), and there is no update form. This section
supplies those, and nothing else; the WX-A semantics are not restated.

### 3.2 Which aggregates are hardware values

A type is a **flat-able type** (`FT`) when:

```text
   FT ::= Bool | Bits<N>                        1 <= N <= 16 (VER04w 3.3)
        | record R(f1: FT, ..., fn: FT)         1 <= n <= 32 (MAX_FIELDS, parser.rs:530)
        | (FT, ..., FT)                         2 <= arity <= 8 (VER04j 4.2)
```

with **nesting depth at most 4**, and the relation "type mentions type" acyclic
(W0203, already). **Depth** is defined once: `Bool` and `Bits<N>` have depth 0;
a record or tuple has depth `1 + max` of its field depths. So `record A(x:
Bits<4>)` is depth 1 and a record of records of records of records of `Bits` is
depth 4; depth 5 is W0817. A model **parameter or result** of FT type is
blastable in `profile hardware` (VER04w 8.4 widened). A
type of any other shape (`List`, `Option`, `Result`, a variant, `Nat`, `Bytes`)
in a position a machine uses (state, input, output, and every parameter and
result of `init`, `step`, `inv`, `out`, `abs`, `boundary`, `ext`, `done`,
`obs`) is **W0817**. In any other position it is still legal in a hardware
document (VER04w 4.3 admits variants), and the blaster refuses a model that
needs it with **W0812**, as today.

Accepted and refused:

```text
   record Acc(acc: Bits<4>, cy: Bool)                       accepted: FT, 5 leaf bits
   record Pair(lo: Acc, hi: Acc)                            accepted: nested, 10 leaf bits
   (Bits<4>, Bool)                                          accepted: tuple, 5 leaf bits
   record Bad1(x: Nat)                                      W0817 when used by a machine; the blaster says W0812
   record Bad2(xs: List<Bits<4>>)                           W0817
   record Bad3(a: Bits<17>)                                 W0811 (the width cap, before anything else)
   record Deep(a: D1) with D1..D5 nested                    W0817: depth 5 > 4
```

The total number of **leaf bits** of a state, an input or an output type is
bounded by section 9. Types form a shared DAG, so a record of 32 fields each of
a record of 32 fields (four levels) names `32^4` leaves without being large in
source. The count is therefore a **memoised per-type sum**, computed once per
named type in dependency order, **with early exit** as soon as the running sum
passes the limit, in `u64` with saturating addition. It is done **before** any
layout is built (an amplification bound, as VER04w 12 says for widths).

### 3.3 Construction and access

Unchanged from VER04j 4.3: positional construction `Acc(e1, e2)`, tuple literal
`(e1, e2)`, record projection `r.f`, tuple projection `t.0` (and `f(x).0`,
`f(x).field` through the adjacent-dot postfix). Typing is VER04j 4.4: arity and
types are checked positionally; `Bits<4>` is not `Bits<5>`; no subtyping through
composites. In the hardware profile a field of type `Bits<N>` is given `Bits<N>`
and nothing implicit widens it (VER04w 4.2).

### 3.4 Equality

`a == b` and `a != b` are **structural and type directed**: both operands must be
the *same* nominal record type (or tuples of componentwise-equal types), else
W0301. It is the conjunction of the leaf equalities, with `Bool == Bool` as XNOR
(VER04w 8.4):

```text
   Acc(a1, c1) == Acc(a2, c2)      is      (a1 == a2) and (c1 == c2)

   a1   a2   c1   c2  |  ==
   0x3  0x3  T    T   |  true
   0x3  0x3  T    F   |  false
   0x3  0x4  T    T   |  false
```

Ordering (`<`, `<=`, ...) on an aggregate is W0301 (VER04j 4.3 already: "Ordering
comparisons are not defined on these types"). `Bits<4> == Bits<5>` stays W0811
(VER04w 4.2).

### 3.5 Update: `set<f>(r, e)`

WX-A has no record update ("no named arguments, defaults or record update",
VER04j 4.3), and a 24-field state written by positional construction at every
step is unreadable and error-prone. This document adds one built-in, written in
the existing static-argument spelling (`extract<hi,lo>`, VER04w 3.5), which the
parser already reads as a `reference` with a `NAME` width:

```text
   set<acc>(s, e)        a copy of s with field acc replaced by e
   set<0>(t, e)          a copy of t with component 0 replaced by e
```

Rules: `s` is a record (or tuple) value; the static argument is a field name (or
a literal component index in range); `e` has exactly the field's type; the result
has the type of `s`. A missing field, a field of another record, an index out of
range, or a type mismatch is **W0301**. The static argument must be a name or
literal, never an expression: an expression there is a parse error, **W0001** (as for
`extract<1+1,0>`). Updates nest:

```text
   set<cy>(set<acc>(s, a), c)           two fields changed, the rest as in s
```

`set` costs **no gates**: it is wiring (section 3.6). It is a `profile hardware`
built-in, reserved by W0810 there (and so in a machine document), like `extract`.
`set<acc>(s, bits<5>(1))` is **W0301** (the argument has the wrong type for the
field); a static argument that is not a name or literal is W0001.

### 3.6 Flattening: how an aggregate becomes bits

The bit-blaster speaks `BitVec` (LSB first, VER04w 8.2). A flat-able value lowers
to **one `BitVec` per leaf** and a structure that remembers where each leaf is.
The layout is by **declaration order, depth first**:

```text
   record IsaState(pc: Bits<12>, acc: Bits<4>, cy: Bool, ...)

   leaf 0   pc      12 bits   flat bits   0..11
   leaf 1   acc      4 bits   flat bits  12..15
   leaf 2   cy       1 bit    flat bit   16
   ...                         the first field occupies the LOWEST flat bits
```

so the **flat vector is `concat(last, ..., second, first)`** and bit `i` of the
flat vector is LSB-first within the leaf and leaf-after-leaf in order. A nested
record is its leaves in place; a tuple is its components in order. The flat
width is the sum of leaf widths and is at most the leaf-bit limit of section 9.

**Names.** Every leaf has one **canonical leaf path**: type-rooted and
dot-joined, the field names and tuple indices from the root of the value, with
no parameter prefix. In `IsaState`, `pc`, `acc`, `cy`; in a nested `Pair`,
`lo.cy`; in a tuple of tuples, `0.1`. The canonical path is what `control`
rows name, what the layout digest hashes and what receipts print. A **port** of
a blasted model is `<param>.<path>` (`s.pc`, `e.b1`), in declaration order, LSB
first, so a port is found by name as VER04w 8.2 requires. Canonical paths are
unique by construction (a record's field names are unique, VER04j 4.2), so this
document has **no collision rule**: nothing is joined with `_`.
`hw_proof::Machine::fields()` wants an identifier and a width per field
(`refine.rs:164-194`). That mapping is the **adapter's** concern (slice 6b): the
adapter forms `f<index>_<path with every dot replaced by underscore>`, whose
index makes the identifier unique whatever the path, and keeps the table from
identifier back to canonical path for diagnostics. A path or identifier over 256
bytes is W0817.

**Lowering (`warrant-bitblast`).** The value type of the lowering becomes

```rust
enum Val<V> { Leaf(V), Agg(Vec<Val<V>>) }   // Agg: the fields/components, in declaration order
```

and each form lowers by the table below. Everything except `eq` and `if` is
wiring and adds **no AND gate** (the budget of VER04w 8.4 still counts the node):

| Form | Lowering | Gates |
|---|---|---|
| construction `R(e1..en)` | `Agg([lower e1, .., lower en])` | 0 |
| projection `r.f`, `t.i` | `Agg(v)[index]` | 0 |
| `set<f>(r, e)` | `Agg(v)` with element `f` replaced | 0 |
| `r1 == r2` | AND of `eq` over matched leaves (XNOR for `Bool`) | per leaf |
| `if c then r1 else r2` | `mux(c, ., .)` per matched leaf | per leaf |
| model call returning an aggregate | inlined, as VER04w 8.4 | as inlined |
| `match` on a record or tuple pattern | refused: **W0812** | n/a |

`match` is refused in v1 because exhaustiveness over aggregates is outside the
bit-blastable fragment of VER04w 8.4 (projection does the same work). A
parameter of aggregate type becomes one input **port per leaf**, named
`<param>.<path>` (`s.acc`), in declaration order, LSB first, so port lookup by
name still works. `Blasted.inputs` and `.outputs` are the ports in that order.

The flatten layout is part of the evidence: the digest of the sorted
`(canonical path, width, offset)` list is in every refine row's `iface` line, so a
reordered field changes the row (the VER18 5.5 conjunct-digest pattern).

**As built (slice 5).** Points this section did not fix:

1. **Result ports.** A scalar result is the port `result`; an aggregate result is
   `result.<path>`, so `Blasted.outputs` is one port per leaf like the inputs. `Port`
   carries `offset`, the flat index of the leaf's bit 0 within its parameter or result.
2. **Lowering entries.** `lower_flat` takes one value per input leaf and returns one per
   result leaf; `lower` keeps the single-value signature for a single-leaf result.
3. **Refusals.** In the blaster a type that is not flat-able (depth over 4, a non-leaf
   field, over 1024 leaf bits, a path over 256 bytes) is **W0812** (3.2); **W0817** stays
   the checker's, for the positions a `machine` uses. 1024 is applied to every value the
   blaster builds, parameters, results and intermediates.
4. **Input limit.** `BlastLimits::max_input_bits` is optional: absent means the profile's
   default (64 or 256), and `validate(profile)` applies the profile's ceiling.
5. **Differential.** Slice 5 compares the evaluator with the `bit-blaster` backend and the
   wiring-only backend. The `Concrete` and `Symbolic` domains of section 14 need
   `hw-proof` and arrive with slice 6b.
6. **For slice 6b.** `lower_flat` does not check `max_input_bits` (the caller creates the
   inputs), so 6b must apply the limit itself on that path. A parameter may be named
   `result`, the name of the scalar output port, so 6b must not merge input and output
   ports by name. The 1024-leaf-bit ceiling covers intermediates: with a state near it, an
   intermediate aggregate containing that state (a pair of it and anything) is W0812. The
   `Concrete` and `Symbolic` differential legs are deferred to 6b.
7. **Work per leaf.** An aggregate `==` or `if` costs one node unit per leaf besides its
   node, charged by the lowering whatever the backend. (The `validate(profile)` of item 4
   is the caller's pre-check; `blast_model` always validates again with `file.profile`.)

### 3.7 The evaluator side

`EvalValue::Tuple` and `Con` already exist. This document adds: (a) a
`set<f>` case in the evaluator (a `Con` or `Tuple` with one element replaced);
(b) structural equality for hardware aggregates is the existing `values_equal`,
which already compares same-type, same-constructor, equal fields; (c) a Rust
function `Evaluator::run_machine(machine, state, inputs) -> Vec<state>` that
applies `step` once per input, used by the lock-step test of section 13 (it is
an API, not a language construct). Work and depth are charged as for any model
call (`CodegenLimits`, `codegen.rs:128`).

**As built (slice 4).** The signature is
`run_machine(&mut self, machine: &str, state: &EvalValue, inputs: &[EvalValue])
-> Result<Vec<EvalValue>, CodegenError>`: the machine is named, and the result is
the state after each step (`inputs.len()` of them; `state` is not repeated). Four
points that this section did not fix:

1. **A second entry, `machine_init_holds(machine, state) -> bool`.** `init` is a
   predicate (4.2), so there is no initial state to start from; a caller that
   means to start from `init` asks. `run_machine` does not require it, so that a
   lock-step run can start at any state.
2. **A document that declares a `machine` or `refines` is checked before anything
   in it is evaluated** (`check_hardware`, default limits, once per evaluator); a
   document that fails gives the checker's code (W0815, W0816, W0817, W0602, else
   W0702) from every call. A document with neither is evaluated unchecked, as
   before. `refines` claims are not run by the evaluator.
3. **The caller's values are untrusted.** The state and every input are checked
   against the declared types, at one work unit per node, before the first step
   (W0702, naming the leaf); a trace longer than `max_work` is W0703 at once.
4. **One run is one evaluation.** The meters are reset on entry and cover the
   whole trace. The host copy meter is applied per step (64 MiB), over the run
   (1 GiB), and to the returned states (64 MiB), each W0703. A step costs what the
   expression `step(s, e)` costs.

`set<f>` is charged as building the same aggregate is (one work unit plus one per
component, and its data). `CheckedMachine` gained `records`, the field types of
the records its state and inputs mention.

## 4. The `machine` declaration

### 4.1 Syntax

```text
machine_decl = "machine" NAME COLON NEWLINE INDENT machine_row { machine_row } DEDENT ;
machine_row  = ( "state" | "inputs" | "init" | "step" | "inv" | "out" ) NAME NEWLINE ;
```

Each row's second word is the **name** of a type (`state`, `inputs`) or of a
model (the rest). Exactly one name per row and one row per line: `state S T` and
`state S inputs I` are **W0815**, read by the parser (slice 2).

**Layout note (amendment).** The Rust parser reads a `model` body as one logical line:
there is no continuation line after a bare `=`. A body that spans lines is wrapped in
parentheses, `= (` on the first line and `)` closing the last, and then parses as one
expression. The examples of 4.4 and 6.4 are written that way, so they parse exactly as
printed (`code/specs/fixtures/warrant-profile-machine-v1/` holds them byte for byte, and a
test extracts them from this file). Row words are contextual (recognised only inside a machine
block). The block uses the same layout rules as `claim` (`INDENT`/`DEDENT`).

```text
   machine Isa:
     state  IsaState          -- a record or tuple of Bool and Bits<N>      (required)
     inputs IsaIn             -- the per-clock input, same shape rule        (required)
     init   isa_init          -- model (s: IsaState) -> Bool                 (required)
     step   isa_step          -- model (s: IsaState, e: IsaIn) -> IsaState   (required)
     inv    isa_inv           -- model (s: IsaState) -> Bool                 (optional)
     out    isa_out           -- model (s: IsaState) -> OutType (FT)         (optional)
```

### 4.2 The meaning of each row

* **`init`** is a **predicate**, not a value: the set of initial states
  (`hw_proof::Machine::init(a) -> 1-bit`, `refine.rs:202`). A single initial
  state is `init(s) = (s == reset_state())`; a set (a "don't care" about some
  bits) is a looser predicate. It is what the `init` obligation of section 6.1
  quantifies over; it is not VER18's second-form reset claim, which also
  involves a reset pin (7.1).
* **`step`** is total and pure: for **every** state and input of the declared
  types, not only reachable ones. That is the whole point of an inductive
  invariant (VER18 5.5): the step is defined everywhere, and `inv` carves out
  where its result is meaningful.
* **`inv`** is a predicate on states. By itself it is only a *claim to be
  discharged* (it is not assumed anywhere until a `refines` claim names it and
  its two inductive obligations pass, section 6.1).
* **`out`** is the Moore output: a pure model of the **state only**, whose result
  type is FT. Absent means the machine has no observable output, and a `refines`
  claim over it is "correct given supplied inputs" (section 7.5).

### 4.3 Checks (W0815)

| Defect | Code |
|---|---|
| a required row missing, or any row twice | **W0815** |
| a row word that is not one of the six | **W0815** |
| a name that is not a type / not a model (W0203 first for an unknown name) | W0203, then **W0815** if it resolves to the wrong kind |
| `init`, `inv` result not `Bool`; `step` result not the state type; `step`'s parameters not exactly `(state, inputs)` in that order; `init`, `inv`, `out` parameter not exactly `(state)` | **W0815** |
| `state` or `inputs` type not FT | **W0817** |
| a model in a machine row that is not in the blastable fragment | **W0812** (the blaster, when asked) |
| two machines with one name; a machine named like a model, record or type | W0201 (the existing duplicate-name code) |
| more than 64 machines in a document, or a machine with a name over 256 bytes | W0602 (the existing document-size budget) |

The checker evaluates **no** model body to check a machine; it checks types and
names only. Whether `step` is the *right* transition is what the claims are for.

### 4.4 Worked example: the accumulator and carry

The Ingot-4 accumulator (4 bits) and carry flag (1 bit) as a specification
machine. The operation is the PF46 `ADD`: `{CY, ACC} <- ACC + operand + CY`, or
"hold".

```text
warrant acc_carry v1 profile machine
  record AccState(acc: Bits<4>, cy: Bool)
  record AccIn(add: Bool, b: Bits<4>)

  -- 4 + 4 + carry fits in 5 bits, 15 + 15 + 1 = 31 < 32: the sum cannot wrap.
  model acc_sum(s: AccState, e: AccIn) -> Bits<5> = (
    zext<5>(s.acc) + zext<5>(e.b) + (if s.cy then bits<5>(1) else bits<5>(0)))

  model acc_step(s: AccState, e: AccIn) -> AccState = (
    if e.add then AccState(extract<3,0>(acc_sum(s, e)), bit(acc_sum(s, e), 4)) else s)

  model acc_init(s: AccState) -> Bool = s == AccState(bits<4>(0), false)

  machine AccCarry:
    state  AccState
    inputs AccIn
    init   acc_init
    step   acc_step
```

Walk one step: `s = (acc 9, cy 1)`, `e = (add true, b 8)`. `acc_sum` is
9 + 8 + 1 = 18 = `1 0010`; `extract<3,0>` is 2, `bit(_, 4)` is 1: the next
state is `(acc 2, cy 1)`. This is the nibble ALU example of VER04w 3.1, as a
transition.

## 5. The `refines` claim

### 5.1 Syntax

```text
refines_decl = "refines" NAME COLON NEWLINE INDENT refines_row { refines_row } DEDENT ;
refines_row  = ROWWORD ( INT | [ INT ] NAME { NAME } ) NEWLINE ;   -- ROWWORD is one of the words below; ONE row per line
```

**As built in slice 2 (amendment, 2026-12-15).** The general production above is
narrowed to the fixed shape of each row word, which is what the table says anyway;
the parser reads exactly these and nothing looser:

```text
refines_row = ( "impl" | "spec" | "abs" | "inv" | "boundary" ) NAME NEWLINE
            | "steps" INT NEWLINE
            | "control" path { path } NEWLINE
            | ( "ext" | "done" | "obs" ) INT NAME NEWLINE ;
path        = seg { "." seg } ;           -- NO space around the dots: lo.cy, 0.1, a.0.b
seg         = NAME | INT ;                -- a field name or a tuple index
INT         = "0" | digit1 { digit } ;    -- ASCII digits, no sign, no suffix, no leading zero, fits a u64
```

`control` takes **leaf paths**, not bare names, because a canonical leaf path is dot-joined
(3.6: `lo.cy`, `0.1`), which `NAME { NAME }` cannot spell. A second name on a one-name row
is how "two rows on one line" shows up, and it is W0816. `impl netlist ...` is refused
**by the parser** (W0816). A row word outside the ten (`refines`), or outside the six
(`machine`), is W0816 / W0815 in the parser. The parser keeps every row in source order,
duplicates included, and bounds what it will hold (64 rows per machine, 256 per refines,
1,024 paths per `control` row, 16 segments per path; over any of them is W0815 or W0816).
The missing, doubled and out-of-range row rules of 4.3 and 5.4 are still the checker's
(slice 3), and until slice 3 lands the checker refuses a document that holds a `machine`
or `refines` (fail closed, W0815 / W0816).

| Row | Form | Required | Meaning |
|---|---|---|---|
| `impl` | `impl M` | yes | the implementation machine `M` (a `machine`; the single word `netlist` in `M`'s place is reserved, section 12.2; there is no string token) |
| `spec` | `spec M` | yes | the specification machine |
| `abs` | `abs f` | yes | model `(s: ImplState) -> SpecState`, **wiring only** (5.3) |
| `steps` | `steps K` | yes | integer literal `K`, `1 <= K <= max_refine_steps` (section 9) |
| `inv` | `inv f` | no | model `(s: ImplState) -> Bool`; default: impl's own `inv`; else `true` |
| `boundary` | `boundary f` | no | model `(s: ImplState) -> Bool`; default `true` |
| `control` | `control p1 p2 ...` | no | canonical **leaf paths** of the impl state that `abs` does not read (5.3) |
| `ext` | `ext k f` | `K > 1` | model `(i_1, .., i_k: ImplInput) -> SpecInput`, for each `k` in `1..K` |
| `done` | `done k f` | `K > 1` | model `(a: SpecState, i_1, .., i_k) -> Bool`, for each `k` in `1..K` |
| `obs` | `obs k f` | if impl has `out` | model `(a: SpecState, i_1, .., i_{k-1}) -> ImplOut`, for each `k` in `1..K` |

The **five-argument form** of the issue is `impl`, `spec`, `abs`, `inv`, `steps`.
For `steps 1` and an impl with no `out`, every other row defaults and that is the
whole claim:

```text
   done 1  = true      ext 1 = identity (ImplInput and SpecInput must then be one type)
```

Rows are written **one per line**, never several on one line. A claim name is
publishable by the rule of section 12.1 (and the id stays open until #20812).

### 5.2 Why the arities are the type system's work

`ext k`, `done k`, `obs k` take **exactly** `k`, `k` and `k-1` impl inputs. That is
VER18's causality rule (`done_k` reads inputs up to clock `k`; `obs_k` reads only
inputs before clock `k`) enforced **by arity**, so no cone analysis is needed and
a hand-built AST that gives `done 1` two inputs is a checker error (W0816), not a
soundness hole. `obs` additionally cannot see the same clock's input because the
impl's output is Moore (decision 5).

### 5.3 `abs` is wiring, and every impl bit is accounted for

The body of `abs` must be a **wire expression**:

```text
   wire ::= param                          the whole impl state, or
          | wire . field | wire . INT      projection, or
          | extract<hi,lo>(wire)           bits of a wire, or
          | concat(wire, wire)             joined wires, or
          | bit(wire, INT)                 one wire bit as Bool, or
          | R(wire, ..)  | (wire, ..)      construction of the spec state or a component
```

No literal, no arithmetic, no `if`, no model call (inline the wiring), no `set`.
The checker evaluates `abs` **abstractly**: each leaf bit of the result is either
a leaf bit of the impl state or a refusal. Then:

1. **Coverage of the spec.** Every leaf bit of the spec state is produced by
   exactly one impl leaf bit; widths match. One source feeding two spec bits is
   **W0816**. A spec bit with no source is **W0301** from source text (the arity or
   width of the construction is wrong, and typing refuses it first); the W0816
   completeness guard behind it is reached only by a hand-built AST.
2. **Completeness of the impl.** Every impl leaf bit is either read by `abs`
   (mapped) or its leaf is named in `control`. A bit that is neither is **W0816**
   ("state bit accounted for by nothing"); a `control` leaf that `abs` also reads
   is **W0816**.
3. **Leaf granularity.** `control` and the completeness rule are per **leaf**:
   if `abs` reads some bits of a leaf and not others, the leaf is partly mapped
   and is **W0816** ("split the leaf": declare two fields).
4. **A bit index beyond the width.** `bit(w, i)` with `i >= N` is the constant
   `false` in the language (VER04w 3.5). That is a literal in disguise, so inside
   `abs` it is **W0816**, with a fixture.
5. v1 has **no don't-care set** (VER18's `D`): `control` leaves are free
   microarchitecture (a fetch phase, an instruction latch), and what justifies
   them is the refine row itself, as `cpu_spec.rs` documents for `IR`.

```text
   impl state bits                     abs wiring               spec state bits
   +---------------------+     +-------------------------+     +----------------+
   | pc  acc  cy  regs.. | --> | each spec bit <- ONE    | --> | pc acc cy ...  |
   | e0 e1 e2 sp  halted |     | impl bit; stack rotated |     +----------------+
   | phase ir            | -x  | phase, ir: `control`    |
   +---------------------+     +-------------------------+
```

### 5.4 Checks (W0816)

| Defect | Code |
|---|---|
| a required row missing or repeated; `ext`/`done`/`obs` index outside `1..K` or repeated; a required `ext`/`done` missing when `K > 1`; `obs k` missing for some `k` when the impl has `out`; `obs` present when it has none | **W0816** |
| `impl` or `spec` not a machine; `abs`, `inv`, `boundary`, `ext`, `done`, `obs` with a wrong signature (the arities of 5.2, the types of 5.1) | **W0816** (type mismatch inside an argument stays W0301) |
| `abs` not a wire expression; coverage, completeness, partial-leaf or out-of-range `bit` failure (5.3) | **W0816** |
| `impl` and `spec` name the same machine | **W0816** |
| `steps` not an integer literal, `0`, or above the ceiling | **W0816** (W0811 is for widths only) |
| `impl` is `netlist ...` (reserved) | **W0816** "impl kind not available" until #20812 |
| the `inv` or `boundary` row's model takes a parameter that is not the impl state type | **W0816** |
| the impl or spec machine's `init` is not satisfiable by any state of its type | not decided here; it surfaces as a vacuity failure (7.4) |

## 6. What a `refines` claim says

### 6.1 The obligations

Notation: `I` the impl machine, `A` the spec machine; `s` an impl state; `i_1, i_2,
..` impl inputs, one fresh free vector per clock; `s_0 = s`, `s_k = I.step(s_{k-1}, i_k)`;
`Inv` the claim's invariant; `B` its boundary; `out = I.out`.

**(1) The invariant, two obligations (VER18 5.5, 1-induction).**

```text
   inv/base :  for all s with I.init(s):                  Inv(s)
   inv/step :  for all s, i with Inv(s):                  Inv( I.step(s, i) )
```

Together they say `Inv` holds in every state reachable from an initial state of
`I`. `Inv` is **not** restricted by `B`: it is an all-clocks invariant, so it
covers mid-instruction states. If the claim has no invariant (the default is
`true`), `inv/base` and `inv/step` are **not emitted**: a row whose property is
constant true has no control that can fire (7.4), so emitting it would be dead
evidence. The `refine` row's `iface` line then records `inv=none` and the report
says "no invariant: refinement stated over ALL states" (VER18 12.4.2, "Inv is
decorative here").

**(2) Initial states map (the Warrant analogue of VER18 5.3's second form, as a predicate; there is no reset pin).**

```text
   init :  for all s with I.init(s):   B(s)  and  A.init( abs(s) )  and  A.inv( abs(s) )
```

Without it the refinement is about boundary states nobody can reach from reset
(VER18 5.6, "Why this is sound as a refinement"). `A.inv(abs(s))` is dropped when
`A` has no `inv`. **A Warrant machine has no reset pin**: reset is the predicate
`init`. A *netlist's* asynchronous reset is #20812's reset claim; nothing here
models it.

**(3) The commuting square, `K` clocks.** Let

```text
   done_k  =  D_k( abs(s), i_1, .., i_k )               (spec side; D_1 = true if K = 1)
   c       =  the least k in 1..K with done_k           (computed from the SPEC; never read from I)
   a       =  abs(s)       e_k = X_k(i_1, .., i_k)      (X is the `ext k` model)
```

then for all `s, i_1, .., i_K` with `B(s)` and `Inv(s)` as the **only premises**,
all of (a) to (e) are **conclusions**; none is ever assumed:

```text
   (a)  done_1 or ... or done_K                                    completes within K clocks
   (b)  B(s_c)  and  Inv(s_c)                                      lands on a boundary, invariant kept
   (b') for 1 <= k < c :  not B(s_k)                               and was NOT on a boundary before
   (c)  abs(s_c)  =  A.step( a, e_c )                               the square commutes
   (d)  for k = 1 .. c :  out(s_{k-1})  =  O_k( a, i_1, .., i_{k-1} )     every output, mandatory
   (e)  A.inv(a)                                                    the spec's own invariant, if any
```

`(d)` is the whole observation row set; it is **mandatory for every field of
`out`** (VER18 5.6, "Memory ports MUST be observed"). Observing nothing is only
possible when the impl has no `out`.

Why each part is there, in one line each: (a) stops a machine that never finishes
choosing its own `c`; (b) says the instruction ends where the next begins;
(b') forces mid states to be recognised as mid (a `B` stuck at true makes (b)
trivial); (c) is the refinement itself; (d) stops "right next state, wrong
fetches"; (e) refuses a claim whose invariant does not imply the spec's own, so
the spec's step is never relied on where it has no meaning (a spec stack pointer
of 3). `(e)` is a disjunct of `Bad` like the rest, never a premise.

`refines` reads the spec machine's `init`, `inv` and `step` only. If the spec
machine declares an `out`, it is **not read** by this claim (the spec's
observations are the `obs k` rows, written against the impl's outputs); the
report prints "spec out unused".

### 6.2 The picture (K = 2)

```text
   boundary s0           clock 1             clock 2
   +------------+      +-----------+       +-------------+
   | B(s0)      | -i1->| s1        | -i2-> | s2          |
   | a = abs s0 |      | c = 1:    |       | c = 2:      |
   +-----+------+      |  B(s1)    |       |  B(s2)      |
         |             +-----+-----+       +------+------+
         | A.step(a, e)      |  c = 1             |  c = 2   (and then not B(s1))
         v                   v                    v
   a' = step_A(a, e)  ==  abs(s1)           ==  abs(s2)
```

### 6.3 Truth table: which clock count is selected

For `K = 2`, with `done_1`, `done_2 = true` (a two-clock instruction in the spec):

| `done_1` | `done_2` | `c` | obligation on `s_1` | obligation on `s_2` |
|---|---|---|---|---|
| true | true | 1 | `B(s_1)`, square at `s_1`, `out(s_0) = O_1` | none (the next instruction's clock) |
| false | true | 2 | `not B(s_1)`, `out(s_1) = O_2` | `B(s_2)`, square at `s_2` |
| false | false | none | violates (a): the claim is refuted | n/a |

A clock count the spec never selects (`done_1` false for every state, or
`done_2 and not done_1` unsatisfiable) is a **vacuity** failure, not a pass
(section 7.4, **W0820**).

### 6.4 Accepted and refused, with the refutation

The two-clock adder **implementation** of the machine of 4.4: a 4-bit add done as two
2-bit halves, the high half one clock later.

```text
  record Acc2State(acc: Bits<4>, cy: Bool, phase: Bool, lo: Bits<2>, c2: Bool, hib: Bits<2>)
  record Acc2Out(phase: Bool, acc: Bits<4>)

  -- clock 1 (phase = false): add the low halves, latch their carry and the high half of b.
  model low_t(s: Acc2State, e: AccIn) -> Bits<3> = (
    zext<3>(extract<1,0>(s.acc)) + zext<3>(extract<1,0>(e.b)) + (if s.cy then bits<3>(1) else bits<3>(0)))
  -- clock 2 (phase = true): add the high halves with the latched carry; write acc and cy.
  model high_t(s: Acc2State) -> Bits<3> = (
    zext<3>(extract<3,2>(s.acc)) + zext<3>(s.hib) + (if s.c2 then bits<3>(1) else bits<3>(0)))

  model acc2_step(s: Acc2State, e: AccIn) -> Acc2State = (
    if s.phase
    then Acc2State(concat(extract<1,0>(high_t(s)), s.lo), bit(high_t(s), 2), false, s.lo, s.c2, s.hib)
    else if e.add
    then Acc2State(s.acc, s.cy, true, extract<1,0>(low_t(s, e)), bit(low_t(s, e), 2), extract<3,2>(e.b))
    else s)

  model acc2_init(s: Acc2State) -> Bool = (not s.phase) and (not s.cy) and s.acc == bits<4>(0)
  model acc2_out(s: Acc2State) -> Acc2Out = Acc2Out(s.phase, s.acc)

  machine AccCarry2:
    state Acc2State
    inputs AccIn
    init acc2_init
    step acc2_step
    out acc2_out
```

(`acc2_init` pins the observable bits and leaves `lo`, `c2`, `hib` free: an
`init` is a predicate. `phase = false` is reset-to-boundary.)

```text
  model acc2_abs(s: Acc2State) -> AccState = AccState(s.acc, s.cy)           -- wiring
  model not_phase(s: Acc2State) -> Bool = not s.phase
  model no_add(a: AccState, i1: AccIn) -> Bool = not i1.add                    -- done 1
  model always2(a: AccState, i1: AccIn, i2: AccIn) -> Bool = true             -- done 2
  model ext1(i1: AccIn) -> AccIn = i1
  model ext2(i1: AccIn, i2: AccIn) -> AccIn = i1       -- the spec sees the FIRST clock's operand
  model obs1(a: AccState) -> Acc2Out = Acc2Out(false, a.acc)
  model obs2(a: AccState, i1: AccIn) -> Acc2Out = Acc2Out(true, a.acc)

  refines acc_two_clock:
    impl     AccCarry2
    spec     AccCarry
    abs      acc2_abs
    steps    2
    boundary not_phase
    control  phase lo c2 hib
    ext 1 ext1
    ext 2 ext2
    done 1 no_add
    done 2 always2
    obs 1 obs1
    obs 2 obs2
```

The claim has no `inv`, so it produces two rows, `init` and `refine`. It is
**accepted** (both rows `checked`): from every boundary state,
`add = false` is one clock that holds, and `add = true` is two clocks that land on
the 5-bit sum. Note `ext2` ignores `i2`: the impl latched `b`'s high half at clock 1,
so a different `b` at clock 2 cannot matter; if the impl had read `i2.b` instead,
the claim would be refuted, which is the point.

**Refused programs.** Each is a diagnostic or a refutation, never a pass.

| Edit | Result |
|---|---|
| `abs` is `AccState(s.acc + bits<4>(0), s.cy)` | W0816: arithmetic in `abs` |
| `control` omitted | W0816: `phase`, `lo`, `c2`, `hib` accounted for by nothing |
| `done 2` missing with `steps 2` | W0816 |
| `obs 2` takes `(a, i1, i2)` | W0816: wrong arity (it would read the clock-2 input) |
| `abs` reads `bit(s.acc, 7)` (index above the width, the constant `false`) | W0816: a literal in disguise |
| `abs` reads only `extract<1,0>(s.acc)` and the spec field is 4 bits | W0816: the leaf `acc` is partly mapped, split it |
| `high_t` ignores `s.c2` | **W0818** at `refine` (c): counterexample `acc = 3, b = 1, cy = 0` (spec: `acc = 4`; impl: `acc = 0`), replayed through the evaluator |
| `boundary` is `true` | **W0818** at (b'): `s_1` has `phase = true` but is claimed boundary |
| `steps 1`, with `ext 2`, `done 2`, `obs 2` removed and `done 1 no_add` kept | **W0818** at (a): `add = true` has no `done_1` (with those rows left in, W0816: index out of range) |
| a field of `Acc2State` of type `Option<Bits<2>>` | W0817 |

## 7. Discharge

### 7.1 The path

A `refines` claim is **lowered**, not translated: the same model text that the
evaluator runs is what is blasted.

```text
   .warrant (profile machine)
        |  parse, check (sections 3 to 5)
        v
   warrant-bitblast  lower<B: Backend>   (VER04w 8.2; aggregates, section 3.6)
        |  B = DomainBackend<hw_proof::Symbolic>      (the adapter VER04w 8.2 anticipates)
        v
   transition system:  state + input edges  ->  next-state + out edges
        |  hw-proof refine driver (generalised, 7.2): unroll K clocks, build Bad
        |            for each obligation (6.1), CNF, cdcl-sat with proof logging,
        |            drat-check under Limits
        v
   evidence rows: <claim>/inv/base  <claim>/inv/step  <claim>/init  <claim>/refine
        |  every SAT model is replayed through the EVALUATOR (second witness)
        v
   rung: checked  (or a W0818 .. W0821 diagnostic; never a pass by default)
```

Rows (VER18 8.5 naming): `inv/base` and `inv/step` are VER18 5.5 `invariant`
rows and exist **only if the claim has an invariant** (6.1); `init` is the
obligation (2) of 6.1 (an analogue of, **not**, VER18 5.3's second-form reset
claim, which also has a reset pin and the citation of the Rust claim); `refine`
is VER18 5.6 (a) to (e) in one CNF. The `refine` row **cites** the others
present, so a claim whose invariant failed cannot print a result for the square.

**The entry point and who calls it.**

```rust
// crate warrant-machine
pub fn discharge(file: &WarrantFile<'_>, checked: &CheckedWarrantModule,
                 claim: &str, limits: &DischargeLimits) -> Result<ClaimReport, Diagnostic>;
pub struct ClaimReport { pub rows: Vec<Row>, pub rung: Rung, pub label: String,
                         pub assumptions: Vec<String> }
```

`DischargeLimits` wraps `hw_proof::Limits` and the blast limits of section 9.
The callers are (i) the `warrant-machine` command line (`gen <doc.warrant>` and
`check <doc.warrant>`), and (ii) a chip program's evidence emitter (slice 7:
`ingot4-proofs`), exactly as `ingot4-proofs` calls `hw-proof` today.

**Receipts.** A claim's rows are written to `<document stem>.receipt` beside the
`.warrant` (for example `code/specs/hardware/ingot4-isa.receipt`), in the
`hw_proof::receipt` row text of VER18 8.2, deterministic byte for byte. The
**netlist digest** field of a row, which a netlist claim fills with the HNL
digest, holds `warrant:<sha256 of the document bytes>`; the `iface` line carries

```text
   impl=<machine> spec=<machine> k=<K> inv=<digest|none> layout=<digest> abs=<digest> shared=<names|none>
```

where `layout` is the flatten digest of 3.6, `abs` the digest of the wire map
and `shared` the models called from both machines' `step` (7.5). `gen` writes the
file; `check` recomputes **everything from the document** (it never trusts a
row), re-runs `drat-check` on every stored certificate, and compares bytes; any
difference, a missing row or an extra row is a failure (fail closed).

### 7.2 What is new in `hw-proof`

`hw-proof`'s refine driver is **netlist-bound**, not just netlist-fed. From
reading `refine_prove.rs` (2,920 lines): `prove_refine` takes a `FlatNetlist`
(`:2539-2575`) and uses it for the row **identity** (`hnl_flat::write` and the
identity digest, `:2560-2569`), for the **controls** (netlist mutations through
`mutate::apply`, `catalogue_in` and `reset_network_candidates`, `:93-96`,
`:2229-2276`) and for the flat **replay** on a second engine (module doc,
`:74-80`). It hard-requires an `Rst` predicate (`:309-314`), at least one
`Boundary` and one `Inv` conjunct (`:317-324`) and a **cited second-form reset
claim** (`:2553-2559`). Obligation (e) and the `init` row have no counterpart in
it, and the `CutAig` that `hnl-aig` builds has a `pub(crate)` field
(`hnl-aig/src/cut.rs:122`), so a Warrant machine cannot simply construct one.

So **slice 6a generalises the driver** over a `TransitionSystem` input:

```text
   TransitionSystem   state/input/next/out edges  +  an identity digest
                      +  a control provider (the mutations a row may use)
                      +  an optional replay engine
   NetlistSystem      the existing path: wraps the FlatNetlist, byte-identical
   WarrantSystem      slice 6b: wraps a blasted Warrant machine
```

with `Rst`, the cited second-form reset and the `Inv`/`Boundary` minimum becoming
properties of the netlist system, not of the driver, and with obligations (e) and
`init` added. The change comes with a **VER18 amendment** (section 16) and the
acceptance that **every committed Ingot-4 receipt stays byte-identical**
(`ingot4-proofs/receipts/cpu.txt`, `blocks.txt`). There is **no second
Bad-builder** and **no fake netlist**: the miter, CNF, solver, checker and row
text are the driver's. Slice 6b is the **`warrant-machine` glue crate** (depends
on `warrant-grammar`, `warrant-bitblast`, `hw-proof`): `DomainBackend`, the
`WarrantSystem`, the control provider, `discharge`, the command line. It lives
apart because `warrant-bitblast` must not depend on `hw-proof` (VER04w 8.2) and
`hw-proof` has no chip or language names (its own header).

The spec-side models (`A.step`, `A.init`, `A.inv`, `ext`, `done`, `obs`) run
through `DomainBackend` into `hw_proof::Machine`'s methods, which are generic over
`BvDomain` exactly for this reason (VER04w 15 row 3).

### 7.3 Counterexamples are replayed

A SAT model is a state and `K` inputs. It is decoded into `EvalValue::Con`
records by the flatten layout, **run through the evaluator**
(`Evaluator::run_machine`), and the failing obligation is re-evaluated there. A
SAT model the evaluator does not confirm is a **bug in the lowering**, reported
as **W0821** with the detail "lowering disagrees with evaluator", never as a
refutation of the user's claim (VER18 6.5, "a failing replay is a failure
regardless"). A confirmed one is **W0818** and prints the decoded state and
inputs, leaf by leaf (canonical paths), and which of `inv/base`, `inv/step`,
`init`, `refine` (a) to (e) failed.

A counterexample state need not be reachable. When the invariant is weaker than
the truth, the counterexample is spurious and the report says so ("the failing
state need not be reachable; strengthen `inv`"), as VER18 12.3 does.

### 7.4 Vacuity and controls (fail closed)

**Order.** Vacuity checks run **before** any refutation is reported: a claim with a
dead premise must say so, not report a refutation that came from the same defect.
An UNSAT answer means something only if the premise is satisfiable. Each claim
checks, each as its own bounded solve (VER18 6.4):

1. `B(s) and Inv(s)` is satisfiable (non-vacuity of the premise);
2. for every `k` in `1..K`, **`c = k` is satisfiable**, that is `done_k and not
   done_1 and ... and not done_{k-1}` under `B(s) and Inv(s)` (every claimed clock
   count is selected by some input). A `k` that is never selected is **W0820**
   ("unreachable clock count");
3. `I.init` is satisfiable.

Two claims that say nothing are refused (**W0820**, "vacuous claim") before any solve:

* a `boundary` or `inv` conjunct that lowers to the **constant true** (for example `true`, or
  `s.n == s.n`): no state violates it, so no control could show that it is compared. Only what
  the lowering folds is seen; a tautology it does not fold is a weaker premise, never an unsound
  one;
* an `init` row with no conclusion that can fail: no boundary, `A.init` constant true, and no
  `A.inv` other than a constant true one.

**Controls** (VER18 7), matched to the driver's own per-conjunct controls
(`refine_prove.rs:57-70`). A **conjunct** is a top-level `and` operand of the
body of a boundary, invariant or `init` model. Every conjunct of every obligation
gets a **flipped** control: its violation clauses are replaced by their holding
counterparts, so the control is SAT exactly where the conjunct holds and is
reached (its guard `c = k`, `mid_{k-1}` is true); the model must satisfy the
constraints, flip that conjunct, leave the real obligation holding, and replay.
The list:

```text
   (a)                                  one
   (b) per Boundary conjunct, per Inv conjunct
   (b')                                 one
   (c) per leaf of the spec state       (every abs leaf)
   (d) per leaf of out, per k           (every out leaf)
   (e)                                  one, if the spec has an inv
   init: per Boundary conjunct, one for A.init, one for A.inv
   inv/base, inv/step: per Inv conjunct
```

A conjunct that **cannot** be reached is **W0820** ("control did not fire:
unreachable conjunct"; the HW06 of the Rust driver; for example (b') on a machine
whose every instruction takes one clock says `K` is larger than it needs). These
controls are, as VER18 14.4 says of the invariant controls, **a self-check that
the builder reads each conjunct and that its guard is reachable**, not
independent evidence.

`A.init` and `A.inv` are flipped **whole**, not conjunct by conjunct, and nothing is lost by it.
Once the real `init` row is UNSAT, every state of `I.init` satisfies every conjunct of both
predicates, so the flip of the whole predicate is SAT exactly when `I.init` is satisfiable, and
so is the flip of each of its conjuncts.

**In addition** each row needs one **sabotaged copy** of the implementation that flips it from
UNSAT to SAT and replays, or W0820. The candidates are, first, the mutants of VER04w 13.3
(`Sabotaged<B: Backend>`, one primitive wrong per instance) run through the same lowering path,
and then, as fallbacks, **edits of the blasted graph**, each offered only to the rows it can
affect:

```text
   edit                           init   inv/base   inv/step   refine
   I.init replaced by true         x        x
   next-state bit k inverted                            x         x
   output bit k inverted                                          x
```

The fallbacks exist because a machine that is only wiring, or an `inv/base` row whose `init`
uses no mutable primitive, has no backend mutant that can change it; without them every such
claim would be W0820. A row's control is therefore not always a `Sabotaged` one; each candidate
has a stable id, and `ClaimReport` names the one that fired. VER04w 13.3 declares `Sabotaged`
**test-only**, so using it inside `discharge` needs an amendment (section 16). Controls use the
same lowering as the claim (`tcb.hw-proof.control-faithful`).

### 7.5 The rung and the words

Every outcome row lists its code, including for `init` and `refine`:

| Result | Rung | Label (exact) or code |
|---|---|---|
| all present rows UNSAT, certificates accepted by `drat-check`, vacuity and controls pass, impl has `out` observed in full | `checked` | `step refinement of a Warrant machine to a Warrant machine; outputs compared: the implementation machine's own declared out; not a statement about any netlist; not a basis for gate.isa-equivalence; DRAT certificates checked by drat-check; assumes the encoder, the lowering and the checker` |
| the same, impl has no `out` | `checked` | `correct given supplied inputs: next state only, no outputs observed; not a statement about any netlist; not a basis for gate.isa-equivalence` |
| `shared` is not `none` (one model is called by both `step`s), appended to either label | unchanged | `; implementation and specification share model text (<names>): the semantics of the shared models rest on the lock-step test (tested), not on this claim` |
| `inv/base`, `inv/step`, `init` or `refine` SAT and replay-confirmed | none | **W0818** (detail: the row and the failing part) |
| any row `Unknown`, or over a budget (conflicts, checker work, ANDs, solves) | none | **W0819** |
| a vacuity failure (7.4 1 to 3) or a control that did not fire | none | **W0820** |
| certificate rejected, replay disagrees with the evaluator, or the engine absent | none | **W0821** |

The reason for the first label's wording is that with a Warrant impl the `out` is
**self-declared**: a micro-architecture whose `out` omits `rom_addr` and fetches
from a wrong address passes every row. The claim is therefore about two Warrant
machines and nothing else, and the label says so.

No label contains `proved`, `verified`, `shipped`, `certified-correct`,
`proof of correctness`, `silicon` or `fabricated` (VER18 8.6; the label test
extends to these strings). A small machine whose total input is at most 16 bits
may *also* be enumerated against the evaluator (VER04w 13); that result is
`exhaustive` and is reported next to, never instead of, the SAT row.

**As built (slice 6b, `warrant-machine`).** Where this differs from 7.1 to 7.5 and 9, this note
is what the code does.

1. **Signature.** The only public entry is `discharge_document(bytes, claim, limits)`: a parsed
   file does not carry its bytes, and the rows name their digest, so the digest is computed from
   the bytes that are parsed and no caller supplies it. `DischargeLimits` is
   `{ hw, blast, max_free_bits, machine }`; `machine` (added in slice 9) is the checker's
   `MachineLimits`, used to admit the document, its split copy and the evaluator's check.
2. **Receipt.** A header (`warrant-machine-receipt 1`, `chip <stem>`, `document warrant:<sha>`, the
   budgets, `assumes <ids>`), then the rows of every claim in claim-name order. No certificate is
   stored, so `check` re-derives each one and runs `drat-check` on it. The `iface` parts are
   `hw-proof`'s (`K=`, `boundary=`, `bonly=`, `inv=`, `abs=`, ... `impl=`, `spec=`, `layout=`,
   `shared=`), with `shared` names joined by `+`; labels are written with `_` for spaces, as every
   `hw-proof` row is.
3. **Invariant rows** come from `hw-proof` itself (VER18 14.7, "As built (slice 6b)").
4. **Which part failed.** The first conjunct that fails alone is reported, in the order (a), (b),
   (b'), (c), (d), (e). The counterexample is the solver's: for the dropped-carry edit of 6.4 it
   need not be `acc = 3, b = 1, cy = 0`.
5. **Controls.** As in 7.4. The `Sabotaged` backends moved into `warrant_bitblast::sabotage`; a
   mutant the blaster refuses keeps its place as the unbroken machine; a mutant lowering that runs
   out of budget is the claim's W0813; at most 64 next-state and
   64 output bits are edited. Every candidate copy is built before the first solve. That should be
   made lazy before Ingot-4, whose machines are much larger.
6. **Codes.** `HW01`, `HW05` are W0819; `HW06`, `HW07` are W0820; `HW04` and engine faults are
   W0821. A model on which the graph, the concrete predicates and the engines differ is a kind of
   its own, `hw_proof::Failure::Disagreement`, and is W0821: the code follows the kind, not the
   words of a message. W0812 and W0813 pass through from the blaster and name the model. The
   checker's wire map, which the miters are built from, is compared with the lowering of the `abs`
   model; a difference is W0821.
7. **Sizes.** One step's input bits (each machine) and `state + K x inputs` are checked before any
   lowering; over either is W0813. The defaults of section 9 apply, `K <= 4` unless raised.
   The 1024-leaf ceiling covers intermediates: a `step` that builds a larger aggregate from a
   legal state is **W0812**, naming the model.
8. **Second witness.** The evaluator is `hw-proof`'s replay engine, and a confirmed counterexample
   is then re-evaluated from the document's models alone. `discharge_document_with` takes a wrapper
   for that engine, so a test can offer a disagreeing one; a wrapper can only make a discharge fail.
9. **Not built.** The optional exhaustive enumeration of 7.5 is not reported. The `DocumentStore`
   interface is written by hand, not generated from `required_capabilities.json`.
10. **A receipt is only of `checked` claims.** A claim at any weaker rung means no receipt.
11. **Known limits.** A row whose obligation folded away, or fell to unit propagation, says so in
    its `collapsed` field and keeps the same label. The failing part named for a refutation is
    found by solving the parts one at a time and falls back to the whole obligation's model if a
    part cannot be decided alone. `shared` lists the models that both `step`s reach, and not those
    shared only by `init`, `inv` or other rows.

### 7.6 What is trusted

`checked` rests on, and the receipt lists, these assumption ids (VER18 9):

| Id | What | Status |
|---|---|---|
| `tcb.drat.checker-correct` | `drat-check` accepts only refutations | existing, open |
| `tcb.bitblast.encoding-correct` | the AIG and Tseitin encoding preserves meaning | existing, open; **here narrowed** by the differential of VER04w 13 |
| `tcb.hw-proof.control-faithful` | the control uses the real pipeline | existing |
| `tcb.warrant.lowering-agrees` | the lowering of this document (aggregates, wiring, `DomainBackend`) computes what the evaluator computes | **proposed** (agreement argument of VER04w 8.3, extended to aggregates by the differential of section 14) |
| `gate.isa-model.warrant-matches-rust` | the Warrant ISA machine equals the Rust `ingot4_isa` model on the lock-step corpus | proposed (id, unsigned); evidence: tested (`warrant-machine/tests/ingot4.rs`), `exhaustive` on the footprints of 11.4 |
| `gate.isa-model.matches-oracles` | the ISA model agrees with `intel4004-simulator` and `intel4004-gatelevel` | existing |

**`gate.isa-model.rust-not-warrant` (VER18:1329) is not retired by this
document.** It is the id for a *netlist* refinement against a Rust ISA model; a
Warrant spec machine can replace the Rust one only in a claim whose **impl is the
bound netlist**, which is #20812's. Nothing here discharges it.

Beyond the catalogue, two things are **not** discharged by any rung and must be said
plainly: (1) the specification machine is *the intended specification* only as
far as a reader of PF46 and the lock-step corpus agree (specification fidelity is
review and `tested`, never `checked`); (2) the Warrant checker's type and width
judgments are trusted as a compiler is, with the VER04w hostile corpus as the only
evidence. Neither rung moves above `checked`.

## 8. Diagnostics

`W0814` to `W0819` are the block VER04w 4.4 reserved. **This document also takes
`W0820` and `W0821`**, which extends that reservation (amendment, section 16);
the next specification that needs a code takes from `W0822`. Reused codes keep
their meaning: W0203 names and cycles, W0301 types and arity, W0602 budgets,
W0801 profile header, W0806 `realizes` binding, W0809 lane, W0810 not admitted /
reserved name, W0811 width and static argument, W0812 not bit-blastable, W0813
bit-blast budget.

| Code | Phase | Trigger |
|---|---|---|
| `W0814` | parse, check (slice 2: the parser reads both triggers) | `machine` or `refines` in a document without `profile machine`; a name reserved by the machine profile used as a model, binding, constructor, record or type |
| `W0815` | parse (shape), check (rows) | a malformed `machine`: missing, duplicate or unknown row, wrong model or type kind, wrong signature or result (4.3) |
| `W0816` | parse (shape), check (rows) | a malformed `refines`: missing, duplicate, out-of-range or wrong-arity row; `abs` not wiring, coverage, completeness, partial-leaf or out-of-range `bit`; `impl` equal to `spec`; `steps` out of range; reserved `impl` kind (5.4) |
| `W0817` | check | an aggregate that is not a hardware value: a field outside `Bool`/`Bits<N>`/FT, depth over 4, leaf-bit limit exceeded, a path or identifier over 256 bytes (3.2, 3.6) |
| `W0818` | discharge | **refuted**: a SAT result replayed and confirmed by the evaluator; the detail names the row and the part (`inv/base`, `inv/step`, `init`, `refine (a)..(e)`) and prints the decoded counterexample |
| `W0819` | discharge | **inconclusive only**: a budget exhausted (conflicts, checker work, ANDs, solves) or the solver answered `Unknown`; the detail carries the reason string |
| `W0820` | discharge | **vacuous or controls dead**: an empty premise, a clock count `c = k` never selected, an unsatisfiable `init`, or a control that did not fire (7.4) |
| `W0821` | discharge | **tool fault**: a certificate rejected by `drat-check`, the lowering disagreeing with the evaluator, or the engine absent; never a statement about the user's claim |

`W0818` to `W0821` are the fail-closed outcomes of VER18 6.5. A caller can branch
on the code and print the detail verbatim; the detail text is part of the test (a
fixture per detail string).

## 9. Limits

Every limit is checked **before** the work it bounds, and each is tied to a
measured need or to an existing constant.

| Limit | Default | Ceiling | Need and source |
|---|---|---|---|
| `MAX_BITS_WIDTH` | 16 | 16 | VER04w 3.3, unchanged |
| aggregate nesting depth (defined in 3.2) | 4 | 4 | bounds the layout walk |
| fields per record | 32 | 32 | `MAX_FIELDS`, `parser.rs:530` (Ingot-4 has 24, plus 2 for the micro-architecture) |
| leaf bits of a state type | 256 | **1024** | ceiling = `hw_proof::MAX_STATE_BITS` (`limits.rs:73`); Ingot-4 at `W = 12` is 120 (ISA) and 129 (micro-architecture); Ingot-8's ISA is about 173 (VER04w 12), which fits the default |
| leaf bits of an input or output type | 64 | 128 | Ingot-4 input is 9 or 17 bits |
| `steps` (`K`) | 4 | **8** | ceiling = `hw_proof::MAX_REFINE_K` (`limits.rs`); Ingot-4 is 2 |
| inductive-invariant depth | 1 | 1 | v1 is 1-induction (VER18 5.5); a bounded `bmc(N)` row is **reserved**, `N <= MAX_BMC_DEPTH = 32` (`limits.rs:71`) and its rung would be `bounded(N)`, never `checked` |
| `max_input_bits` of one blasted step (state + input leaves), `profile machine` | 256 | **512** | need: 138 for the Ingot-4 micro-architecture (129 + 9), about 190 for an Ingot-8 step; raised only by a spec change. The hardware profile keeps 64 / 160 (VER04w 12). The ceiling is **selected from `file.profile` inside `BlastLimits::validate`**, never by the caller |
| free bits of one `refine` obligation (state + `K` x input leaves) | 512 | **2048** | = 1024 + 8 x 128, the most the three ceilings above can reach; Ingot-4 is 129 + 2 x 9 = 147. Checked before the unroll |
| machines and `refines` claims per document | 64 / 256 | the same | document-size budget (W0602) |
| `hw-proof` budgets (conflicts, checker work, `max_refine_ands`, solves, controls) | `hw_proof::Limits` as the caller sets them; the `gen`/`check` command line uses a **finite default** of 10,000 conflicts, `2^27` checker work and 8,192 refine ANDs (the Ingot-4 values) when none is given | `hw-proof`'s ceilings, which the command line cannot exceed | **reused unchanged**: the Ingot-4 CPU rows run at 10,000 conflicts, `2^27` checker work, 8,192 refine ANDs (`ingot4-proofs`, VER18 12.4.2) |
| bit-blast work and depth | VER04w 12 (`max_lower_nodes` 1,000,000; depth 64) | same | unchanged; one depth counter across every inlined call |

**Depth and the unrolled copies.** The `K` unrolled copies of `step` are fed their
state as **already-lowered values** (the previous copy's output edges), not as
nested calls, so they add **no depth**; each copy's lowering is still charged to
the same `max_lower_nodes` and `max_ands` budgets. `steps` above 4 needs
`DischargeLimits.machine.max_steps` and `hw.max_refine_k` raised (ceiling 8);
`steps 8` over a large `step` is then stopped before the SAT solver by the driver's
AND budget for the unroll, **W0819** (section 7: a budget of the driver), and a
lowering over the blaster's own node or AND budget is W0813. What does count is the depth of one
`step`: an Ingot-4 `step` written as one nested `if` ladder (a 21-arm opcode
ladder, a 16-arm register-read ladder, `set` nesting) is at risk of 45 to 60 of
the 64 allowed. Decision 16 therefore prescribes **one model per next-state
field** (11.2) and slice 7 measures the depth.

### 9.1 Names and files from a document

A `.warrant` document is untrusted input. Four rules keep its names from
reaching the file system or forging a receipt line:

1. **Package names** used by the VER29 second lookup (12.1) must match the
   identifier grammar (ASCII letter, then letters, digits, `_` or `-`; at most
   64 bytes) **before** they are joined to `code/specs/hardware/`. `/`, `\`,
   `.`, `..` and NUL can therefore never appear. The resolved path is
   canonicalised and must still lie inside `code/specs/hardware/`; a symlink that
   leaves the directory is refused, so the existence-only reader is not an
   oracle for arbitrary paths.
2. **The receipt path** of 7.1 uses only the basename of the document stem. `gen`
   writes a temporary file in the same directory and renames it into place. It
   refuses a target that is a symlink or not a regular file, and refuses to
   overwrite a file whose first line is not a receipt header.
3. **Field, model and machine names** are limited to the identifier grammar.
   So a canonical leaf path (3.6), an `f<index>_<path>` identifier or an `iface`
   value can never contain a newline, `|` or `=`, and cannot split or forge a
   receipt row. `check`'s byte comparison is a second line of defence, not the
   first.
4. **Budgets are always finite.** Every `hw-proof` call made by `discharge`
   carries the budgets of the table above (the command-line default when the
   caller gives none), so a hostile document ends in W0819, never a hang
   (section 14).

## 10. Why this is not circular

A refinement between two machines written in the same language by the same
author can agree on a shared mistake. Three things stand against that:

* `abs` is wiring (decision 6); the spec cannot "help" the impl by computing.
  A claim with `impl` and `spec` naming one machine is refused (W0816).
* The ISA machine is checked against the Rust `ingot4_isa` model by a lock-step
  differential over the whole opcode space (section 13, slice 7), and the Rust
  model against the 4004 oracles (existing, `gate.isa-model.matches-oracles`).
  That is `tested`, honestly labelled; it narrows, and does not close, the
  specification-fidelity gap.
* The evaluator replays every SAT model (7.3): the lowering is checked against
  an independent implementation of the same semantics (VER04w 8.3).

What this is **not** protected against, and says: the impl and spec may call the
same models. **The Ingot-4 claim covers sequencing, latching and stack rotation
only; instruction semantics are shared text and rest on the lock-step (tested).**
The label carries that sentence whenever the two `step`s share a callee (7.5,
`shared=`). Self-declared impl outputs are a second limit (7.5).

## 11. Worked example: the Ingot-4 top claim

Written for `W = 12`, from PF46 section 5, VER18 12.4 and `cpu_spec.rs`. The
state map is the one the Rust refinement claim already uses; nothing here is
invented. It is a **sketch**: the full 21-opcode text is slice 7.

### 11.1 The types

```text
warrant ingot4_isa v1 profile machine
  model Pc = Bits<12>
  model Nib = Bits<4>

  -- the ISA state: 24 fields, 120 bits (12+4+1 + 16*4 + 3*12 + 2+1)
  record IsaState(pc: Pc, acc: Nib, cy: Bool,
                  r0: Nib, r1: Nib, r2: Nib, r3: Nib, r4: Nib, r5: Nib, r6: Nib, r7: Nib,
                  r8: Nib, r9: Nib, r10: Nib, r11: Nib, r12: Nib, r13: Nib, r14: Nib, r15: Nib,
                  stack0: Pc, stack1: Pc, stack2: Pc, sp: Bits<2>, halted: Bool)

  -- what one ISA step sees: the first byte, the second byte (if any), the TEST pin
  record IsaIn(b1: Bits<8>, b2: Bits<8>, test: Bool)

  -- the micro-architecture: the ISA fields, but the stack is the netlist's rotation e0..e2,
  -- plus a fetch phase and an instruction latch (129 bits)
  record UState(pc: Pc, acc: Nib, cy: Bool,
                r0: Nib, ..., r15: Nib,              -- r1 to r14 as in IsaState
                e0: Pc, e1: Pc, e2: Pc, sp: Bits<2>, halted: Bool,
                phase: Bool, ir: Bits<8>)
  record UIn(rom: Bits<8>, test: Bool)               -- one clock: the ROM byte and TEST (9 bits)
  record UOut(rom_addr: Pc, cy: Bool, halted: Bool, phase: Bool)   -- Moore: the state only
```

There are no arrays (decision 16): the 16-register file is 16 fields. Reading
`R[n]` is a 16-arm ladder and writing is `if n == k then set<rk>(...)` sixteen
times, so each is its **own model** over the fields it needs, not inlined into one
big `step`.

### 11.2 The ISA machine, one model per next-state field

The style is that of `ingot4-isa/src/step.rs:17-27`: one function per next-state
field. It keeps every nested `if` shallow (the depth budget of section 9) and lets
the micro-architecture reuse **helpers over the fields they need**, never over
`IsaState` (a helper typed `IsaState -> ..` cannot be called with a `UState`).

```text
  -- helpers over plain fields (shared text, see 11.3)
  model reg_read(r0: Nib, r1: Nib, ..., r15: Nib, n: Nib) -> Nib =
    if n == bits<4>(0) then r0 else if n == bits<4>(1) then r1 else ... else r15
  model add5(acc: Nib, rn: Nib, cy: Bool) -> Bits<5> =        -- PF46: {CY,ACC} <- ACC + Rn + CY
    zext<5>(acc) + zext<5>(rn) + (if cy then bits<5>(1) else bits<5>(0))
  model hi(b1: Bits<8>) -> Nib = extract<7,4>(b1)
  model lo(b1: Bits<8>) -> Nib = extract<3,0>(b1)

  -- one model per next-state field of the ISA state (a, b1, b2 are the fields they read)
  model isa_acc(s: IsaState, e: IsaIn) -> Nib =
    if s.halted then s.acc
    else if hi(e.b1) == bits<4>(13) then lo(e.b1)                                   -- LDM
    else if hi(e.b1) == bits<4>(8)
      then extract<3,0>(add5(s.acc, reg_read(s.r0, ..., s.r15, lo(e.b1)), s.cy))    -- ADD
    else if hi(e.b1) == bits<4>(10) then reg_read(s.r0, ..., s.r15, lo(e.b1))       -- LD
    else s.acc                                                                     -- (the other arms: slice 7)
  model isa_cy(s: IsaState, e: IsaIn) -> Bool = ...
  model isa_pc(s: IsaState, e: IsaIn) -> Pc =
    if s.halted then s.pc
    else if hi(e.b1) == bits<4>(4) then concat(lo(e.b1), e.b2)                      -- JUN
    else s.pc + bits<12>(1)                                                         -- one-byte (the 2-byte arms: slice 7)
  model isa_halted(s: IsaState, e: IsaIn) -> Bool = s.halted or e.b1 == bits<8>(1) -- HLT
  -- ... one model for each of the other 21 fields: r0..r15, stack0..2, sp

  model isa_step(s: IsaState, e: IsaIn) -> IsaState =
    IsaState(isa_pc(s, e), isa_acc(s, e), isa_cy(s, e), isa_r0(s, e), ..., isa_r15(s, e),
             isa_stack0(s, e), isa_stack1(s, e), isa_stack2(s, e), isa_sp(s, e), isa_halted(s, e))

  model isa_reset() -> IsaState = IsaState(bits<12>(0), bits<4>(0), false, ..., bits<2>(0), false)
  model isa_init(s: IsaState) -> Bool = s == isa_reset()      -- every field 0 (State::reset)
  model isa_inv(s: IsaState) -> Bool = s.sp != bits<2>(3)     -- VER18 12.3: the stack pointer is never 3

  machine Ingot4Isa:
    state IsaState
    inputs IsaIn
    init isa_init
    step isa_step
    inv isa_inv
```

The opcode table is **21 opcodes**, `ingot4-isa/src/opcodes.rs:10-18`: `NOP HLT JCN
FIM JUN JMS ADD SUB LD XCH BBL LDM CLB CLC IAC CMC CMA RAL RAR TCC TCS`. The
sketch above shows `LDM`, `ADD`, `LD`, `JUN`, `HLT` and the halted identity; the
other sixteen are slice 7.

### 11.3 The micro-architecture and the claim

`Ingot4Uarch` is the byte-serial machine of PF46d section 5: one byte per clock;
a two-byte instruction latches the first byte into `ir` and executes at the second
clock. Its fields are the same ISA fields, with the stack under the netlist's names
`e0..e2`, plus `phase` and `ir`. It is written the same way, one model per
next-state field. In phase 0 it decodes `e.rom`; in phase 1 it decodes the latch `ir` and
takes `e.rom` as the operand:

```text
  model u_acc(s: UState, e: UIn) -> Nib =
    if s.halted or s.phase then s.acc            -- no two-byte instruction writes ACC
    else if hi(e.rom) == bits<4>(8)
      then extract<3,0>(add5(s.acc, u_reg_read(s.r0, ..., s.r15, lo(e.rom)), s.cy))
    else s.acc                                   -- (the other arms)
  model fetch_only(s: UState, e: UIn) -> Bool = not s.phase and two_byte(e.rom)
  model u_phase(s: UState, e: UIn) -> Bool = not s.halted and fetch_only(s, e)
  model u_ir(s: UState, e: UIn) -> Bits<8> = if not s.halted and fetch_only(s, e) then e.rom else s.ir
  -- ... one model per field; u_step assembles UState(...)

  model uarch_init(s: UState) -> Bool = uarch_abs(s) == isa_reset() and (not s.phase)
  model uarch_out(s: UState) -> UOut = UOut(s.pc, s.cy, s.halted, s.phase)

  machine Ingot4Uarch:
    state UState
    inputs UIn
    init uarch_init
    step u_step
    out uarch_out
```

`uarch_init` pins the **120 mapped bits** to the reset state and `phase` to false;
**`ir` is free**. The Rust refinement claim zeroes `ir` only in the separate first-form
`reset-all` claim (`ingot4-proofs/src/cpu.rs:165-171`); the refinement treats `ir`
as a control flop, justified by the refine row itself (`cpu_spec.rs`). The `init`
row is therefore nearly a restatement of `uarch_abs` and the reset state; the
independent evidence about reset is #20812's reset claims.

The state map and the claim:

```text
  -- abs: wiring. Oracle slot k is netlist slot (k+1) mod 3  (cpu_spec.rs, ORACLE_FROM_KIT):
  --   stack0 = e1, stack1 = e2, stack2 = e0
  model uarch_abs(s: UState) -> IsaState =
    IsaState(s.pc, s.acc, s.cy, s.r0, ..., s.r15, s.e1, s.e2, s.e0, s.sp, s.halted)

  model at_boundary(s: UState) -> Bool = not s.phase
  model ptr_not_three(s: UState) -> Bool = s.sp != bits<2>(3)

  -- length(b1) = 2 for JCN (hi 1), JUN (hi 4), JMS (hi 5) and FIM Pp (hi 2, lo even); else 1 (PF46 4.2)
  model two_byte(b1: Bits<8>) -> Bool =
    hi(b1) == bits<4>(1) or hi(b1) == bits<4>(4) or hi(b1) == bits<4>(5)
    or (hi(b1) == bits<4>(2) and bit(b1, 0) == false)
  model done1(a: IsaState, i1: UIn) -> Bool = a.halted or not two_byte(i1.rom)
  model done2(a: IsaState, i1: UIn, i2: UIn) -> Bool = true
  model ext1(i1: UIn) -> IsaIn = IsaIn(i1.rom, bits<8>(0), i1.test)
  model ext2(i1: UIn, i2: UIn) -> IsaIn = IsaIn(i1.rom, i2.rom, i2.test)
  model obs1(a: IsaState) -> UOut = UOut(a.pc, a.cy, a.halted, false)
  model obs2(a: IsaState, i1: UIn) -> UOut = UOut(a.pc + bits<12>(1), a.cy, a.halted, true)

  refines step:
    impl     Ingot4Uarch
    spec     Ingot4Isa
    abs      uarch_abs
    inv      ptr_not_three
    steps    2
    boundary at_boundary
    control  phase
    control  ir
    ext 1 ext1
    ext 2 ext2
    done 1 done1
    done 2 done2
    obs 1 obs1
    obs 2 obs2
```

How each line is the line of the Rust refinement claim: `abs` is `abs_map` (wiring
with the stack rotation); `control` is "`IR` is a control flop" (`cpu_spec.rs`);
`boundary` is `PhaseZero`; `inv` is `PtrNotThreeAt`; `done`, `ext`, `obs` are the
table of `cpu_spec.rs`. `obs 2` writes `pc + 1`; the Rust model has
`mux(halted, pc, pc + 1)` (`ingot4-isa/src/step.rs:155-156`). The two are equal
under the clock-2 guard: clock 2 is selected only when `done1` is false, which
requires `a.halted` false, where the mux is `pc + 1`. `dbg` is not an output of
`UOut` because it reads the **same clock's** `rom_data` (a Mealy output, decision 5
and 17): it has its own combinational claim in the netlist world
(`cpu-w{W}/dbg/miter`) and is **uncovered** here.

**What the Rust claim has that this one does not.** The Rust claim has an `Rst`
predicate (the `rst` pin high), a cited second-form reset claim, and assumes `NOT
Rst` at each clock (`cpu_spec.rs:527`, `:537`). A Warrant machine has no reset pin,
so none of those exist here; they are #20812's. A halted machine is one clock with
the identity (`done1` is true because of `a.halted`), as VER18 12.4 settles.

The rows the claim produces: `step/inv/base`, `step/inv/step`, `step/init`,
`step/refine`. A mutant that rotates the stack wrongly (`stack0 = e0`) is **W0818**
at `refine` (c) for the first `JMS` followed by `BBL`, the same fault `tests/cpu.rs`
plants today. The wiring check also refuses `s.e0` read twice (W0816).

**The label** is that of 7.5 with the `shared` suffix, and the suffix lists only the models
both `step`s call (`add5`, `carry_bit`, `hi`, `jcn_any`, `lo`, `two_byte`). It under-reports
what the claim takes on trust: the one-byte arms of the two machines are also the same text
(11.4, item 1). The `out` is the micro-architecture's own.

### 11.4 As built (slice 7)

The document is `code/specs/hardware/ingot4-isa.warrant`; its receipt is
`code/specs/hardware/ingot4-isa.receipt`, written by `warrant-machine gen` and re-derived by
`warrant-machine check` (in `warrant-machine`'s BUILD) and by
`warrant-machine/tests/ingot4.rs`. The four rows `step/inv/base`, `step/inv/step`,
`step/init` and `step/refine` are `checked` under the default budgets of section 9 (the
`refine` miter has 5,993 AND nodes of 8,192; `gen` takes about 1 s in a release build). The
build tool registers the two files as repository inputs of `warrant-machine`.

**What the claim establishes, and what it does not.** It establishes phase sequencing, `IR`
latching, the `PC` advancing by one per byte, the `JCN` page, `TEST` sampled at clock 2, push,
pop and the stack rotation, the fetch-address outputs and the halted hold. It establishes
**nothing about one-byte datapath semantics**: those rest on the lock-step test.

Where this differs from the sketch above:

1. **Shared text.** The `u_acc` and `u_cy` arms are the `isa_acc` and `isa_cy` arms with
   `e.rom` for `e.b1` and the phase in the guard, and so are the `XCH` and `FIM` arms of the
   registers. Both sides also call `add5`, `carry_bit`, `hi`, `jcn_any`, `lo` and `two_byte`,
   which the label names. The micro-architecture has its own register read (`u_reg_read`, four
   levels of multiplexers), `SUB` (`u_sub5`, the adder; `sub5` is arithmetic) and `JCN`
   condition (`u_jcn_taken`, as PF46d 4.3 builds it), and a broken point in any of the three,
   on either side, is refuted.
2. **A halted micro-architecture clears `phase` and holds `ir`.** PF46d contradicts itself
   here: 4.2 gates `next_phase` with `run`, so `phase` reads 0 after a halted clock, while the
   prose of 5 says `IR` and `phase` hold. The netlist (`ingot4-netlist/src/top.rs`) does what
   4.2 says, and so does this document; #20812, which binds the netlist to the claim, will
   rely on it. A halted state with `phase` set is not reachable from reset (`HLT` executes in
   phase 0). `ir` is written only while running, which the sketch did not say.
3. **The tests live in `warrant-machine`**, with `ingot4-isa` as a development dependency,
   not in `ingot4-proofs`.
4. **The lazy construction of controls** that note 5 of 7.5 asked for before Ingot-4 was not
   needed at these sizes and is not built.

**Lowering depth**, measured as the least `max_depth` at which each model lowers (limit 64,
bound of slice 7: 48):

| model | ISA | micro-architecture |
|---|---|---|
| `pc` | 17 | 16 |
| `acc` | 29 | 22 |
| `cy` | 26 | 19 |
| `r0` to `r15`, each | 10 | 11 |
| the three stack slots, each | 8 | 8 |
| `sp` | 9 | 9 |
| `halted` | 4 | 6 |
| `phase`, `ir` | none | 12, 13 |
| **the whole `step`** | **32** | **25** |

**Lock-step** between `Ingot4Isa` and `ingot4_isa`, which agree on every case run.

| footprint, with every combination run | cases | word |
|---|---|---|
| `ADD` and `SUB`: register number x `ACC` x that register x `CY` | 8,192 each | `exhaustive` |
| the `F` row: low nibble x `ACC` x `CY` | 512 | `exhaustive` |
| `JCN`: condition x `ACC` x `CY` x `TEST` | 1,024 | `exhaustive` |
| `FIM`: register pair x second byte | 2,048 | `exhaustive` |

"Exhaustive" is about the named values only; the rest of the state is drawn from a seeded
generator, and the machine is running. Everything else is `tested`: all 256 first bytes,
second bytes `00`, `FF` and `5A`, both `TEST` values, over every `sp` (3 included), halted or
not, three classes of `ACC`, both `CY` and six `PC` edges, plus 20,000 random cases;
`two_byte`, `done1`, `obs1` and `obs2` against the Rust clock count and fetch addresses.

## 12. Scope boundaries: VER29, #20812, VER18, VER33b

This section states edges only. Each of these is designed by its own document.

### 12.1 VER29 contract ids

ING00 6.4 fixes the published id of the claim: `contract.ingot4-isa.step`
(`contract.<package>.<claim>`, VER29 3.1; `ingot4.isa.step` stays the informal
name). **Owner decision (Q1):** VER29 gains a second lookup,
`code/specs/hardware/<package>.warrant`, keyed on `refines <claim>:` (VER29 3.2
reads a `claim <claim>:` block in the top-level `code/specs/<package>.warrant`;
VER04w section 11 keeps hardware documents out of the top level). It is an
**error if both locations define the package**. The reader of that second lookup
is **existence-only**: it finds the name and reads nothing else, so `vos-link`
need not accept the profile. The VER29 edit is in section 16.

**No row of this document makes `contract.ingot4-isa.step` `checked`.** The id
stays **open**, with the reason "impl is not the bound netlist", until #20812
binds the netlist to the claim by digest. A `checked` `refines` row here is a
statement about two Warrant machines (7.5), and a software proof cites the
contract id, never the netlist (ING00 6.4).

### 12.2 #20812: the HNL binding

#20812 binds a claim to a netlist by SHA-256 and builds one miter between the
`hnl-aig` import and the `BvDomain` side. This document reserves one thing for
it: the `impl` row accepts a second kind, written with the single reserved word
`netlist` in the machine's place (no string token is added here), which in
v1 is **refused** (W0816, "impl kind not available"). The shape of the netlist
row, the port classification, the reset claim and the clocking assumptions
(`gate.reset.single-clock`, `gate.memory.abstraction`, `gate.rom.latency-zero`)
are all #20812's. The point of the reservation is that the **spec side, `abs`,
`done`, `ext`, `obs` and `boundary` written here are exactly what the netlist
claim reuses**, so the Rust `cpu_spec.rs` can be replaced by this text without
another design.

### 12.3 VER18 and VER33b

VER18 5.6 is the semantics; this document is its Warrant surface. VER33b's word
`Refines` is a different, WIR-level claim (`forall p, exists n, Matches(...)` over a
run of a lifted program, section 5). What is **reused** from VER33b is vocabulary
and its two discipline rules: a refinement quantifies over the **complete** domain of the
implementation (an `abs` or `ext` may not narrow it: no `Env`, no `filter`), and it
is **fail closed** (a mismatched signature, an unrepresentable value or a missing
observation makes the goal false or inadmissible, never a quiet pass). Where the
two documents use one word for two things (`embed` of VER33b is the role of `abs`
here, one direction: impl to spec), this document uses **`abs`**, VER18's word, and
says `refines` for the claim form only. It does not use `Matches` or `embed`.

## 13. Slice plan

Each slice is one PR. Sizes are rough source plus test lines. Every slice:
coverage at or above 95% for touched files, literate module headers with a truth
table or worked example, a `CHANGELOG.d` shard, and `/security-review` before the
push. Slices 5, 6b and 7 are blocked on **#21591** (`warrant-bitblast` and the
`Backend` trait); slices 1 to 4, 6a and 8 are not.

| # | Slice | Size | Depends on | Acceptance |
|---|---|---|---|---|
| 1 | **This specification** (no code, no registry edit) | docs | none | owner review; the VER04i registry rows and the other amendments of section 16 land in the one follow-up PR after #21591 merges (decision 18) |
| 2 | **Grammar, parser and the lane gate**: `profile machine`; contextual `machine`/`refines` and their rows (new `Declaration` variants); the W0809 extension for `machine` (the `_hardware` entries read `file.profile`, no parameter added); W0814 | 450 + 600 | none (shares the gate code with VER04w slice 2, merged) | positive and negative fixtures in `code/specs/fixtures/warrant-profile-machine-v1/`; every non-hardware Rust entry returns W0809 for `profile machine`, `realizes` included; the shared `.grammar` and `.tokens` and the v0 pins (`v0_compat.rs:216`) are byte-identical; a pure v1 document with a model named `machine` still checks |
| 3 | **Checker**: FT types and W0817 in `profile hardware`; the `set` reservation (W0810) and typing; machine rows and W0815; `refines` rows, arities, the wiring-only `abs` abstract evaluation, coverage, completeness, W0816 | 700 + 900 | 2 | every line of the tables in 3.2, 4.3, 5.4 has a fixture; the accepted examples of 4.4, 6.4 and 11 check; no model body is evaluated by the checker |
| 4 | **Evaluator and records/tuples runtime**: `set<f>`, structural equality of aggregates under the hardware profile, `Evaluator::run_machine`, the accumulator machine of 4.4 as `tests/machine_eval.rs` | 300 + 400 | 3 | exhaustive run of `acc_step` over its 2^10 states-and-inputs; `run_machine` agrees with hand-computed traces; work and depth budgets apply |
| 5 | **Bit-blast of aggregates**: `Val<V>`, flatten layout and `<param>.<path>` ports, `set`, `eq` and `if` over aggregates, `max_input_bits` 256 / 512 chosen from `file.profile` in `BlastLimits::validate`; the differential extended to aggregate models | 400 + 600 | **#21591**, 3, 4 | the differential of VER04w 13 passes for every aggregate form; flatten layout test pinned by path, offset and width; W0812 for `match` on a record; W0813 for the node, AND and depth budgets |
| 6a | **Generalise the `hw-proof` refine driver** over a `TransitionSystem` input (7.2): `NetlistSystem` (existing path), obligations (e) and `init`, controls through a provider, identity digest, optional replay engine; VER18 amendment | 900 + 1,000 | none (parallel to 3 to 5) | **every committed Ingot-4 receipt (`cpu.txt`, `blocks.txt`) is byte-identical**; a toy hand-built `TransitionSystem` is `checked` and its sabotage is W0818-shaped; coverage at or above 95% |
| 6b | **The `warrant-machine` glue** (7.1, 7.2): `DomainBackend<D>`, `WarrantSystem`, per-conjunct controls plus the `Sabotaged<B>` mutants, `discharge`, the receipt and the `gen`/`check` command line, W0818 to W0821 with their detail strings, the labels of 7.5 | 900 + 1,000 | 5, 6a | the two-clock adder of 6.4 is `checked` (rows `init`, `refine`) and every refused edit of 6.4 gives the stated code; every control fires; a SAT result the evaluator disagrees with is W0821; `check` reproduces `gen` byte for byte |
| 7 | **The Ingot-4 claim**: `code/specs/hardware/ingot4-isa.warrant` (the 21-opcode ISA machine, the micro-architecture, the claim of 11), the lock-step differential against `ingot4_isa`, and the **lowering-depth measurement** | 600 `.warrant` + 400 | 6b | the claim is `checked` at `W = 12` with the label of 7.5 (shared-text suffix included); **the measured maximum lowering depth of each next-state model and of the whole `step` is recorded and is at most 48 of the 64 allowed**; the lock-step test runs every `(state shape, b1, b2, test)` class including every opcode and the halted identity; the stack-rotation mutant is a test |
| 8 | **Cross-lane refusals**: a shared fixture `lane-refusal.warrant` for `profile machine`, a refusal test in the TypeScript lanes and the Python oracle, `vos-model-sat` and `vos-link` audits, `warrant-corpus-gen` (the gate lands in slice 2 for Rust; this slice does the rest and the audit table of VER04w 9.3) | 200 + 300 | 2 | each non-Rust lane's test pins "unsupported in this lane"; no top-level `code/specs/*.warrant` declares `profile machine` (a test, as VER04w 11) |
| 9 | **Hostile-input tests and the mutation sweep**: the list of section 14 as a table-driven suite, and a single-edit mutation sweep of the Ingot-4 `step` model like the 2,594-edit sweep of the netlist | 0 + 1,200 | 7 | every case of section 14 gives exactly its code; the sweep classifies each edit as caught or shown equivalent by the same engine |

Slices 3 and 8 may proceed in parallel after slice 2 lands; slice 4 does not wait
for #21591; slice 6a does not wait for anything and is the riskiest slice, so it
should start first. Slices 5 to 7 are blocked on #21591.

## 14. Hostile-input and differential test plan

Every row is a test with the exact code (a refusal is a fixture with
`-- expect:`), in release and debug builds (VER04w 13.4 for the shared panic
rules). A hostile `.warrant`, AST or machine must produce a diagnostic, never a
panic, hang or allocation proportional to an attacker number.

| Area | Cases |
|---|---|
| Aggregates | depth 4 accepted and depth 5 refused (W0817); 32 fields accepted and 33 refused (existing); 8-tuple accepted and 9 refused; leaf-bit limit at exactly the default, +1, and the ceiling, +1 (W0817, **before** the layout is built); a 32-field record of 32-field records of 32-field records of 32-field records (a shared DAG of `32^4` leaves: W0817 by early exit, no allocation proportional to it); a 300-byte path (W0817); a field of `List`, `Option`, `Nat`, a variant (W0817); a record containing itself (W0203) |
| Equality, `set` | `==` across two record types and across a record and a tuple (W0301); `<` on a record (W0301); `set<nope>` (W0301); `set<acc>(s, bits<5>(1))` (W0301); `set<acc>(s, e)` with a non-literal, non-name static argument (W0001); `set<3>` on a 2-tuple (W0301); `set` as a model name (W0810) |
| `machine` | each row missing, doubled, misspelled (W0815); `step` result a different record; `init` returning `Bits<1>`; `inputs` a `Nat`; machine named like a model (W0201); 65 machines (W0602); `machine` in a `profile hardware` document (W0814) |
| `refines` | `steps` 0, 9, `1 + 1`, a name (W0816); `done 3` with `steps 2`; `ext 1` twice; `obs` without `out`; a missing `obs` with `out`; arity off by one on each of `ext`, `done`, `obs`; `impl` equal to `spec`; `impl netlist ...` (W0816) |
| `abs` | each forbidden form: a literal, `+`, `if`, a model call, `set`; `bit(x, 7)` on a 4-bit leaf (W0816); a partly mapped leaf (W0816); a spec bit fed twice; a spec bit with no source (W0301 from source, W0816 for a hand-built AST); an impl bit in neither `abs` nor `control`; a `control` leaf `abs` reads; an `abs` that is correct only by `extract<3,0>` of a `concat` (accepted) |
| Budgets | a 1,100-deep chain of models each calling the next (W0602, no stack overflow, the checker's depth budget); `steps 8` over a large `step` (W0816 under the default limits; W0819 from the unroll with the limits raised); a 10 MB source (the existing source budget) |
| Lane gate | each non-Rust entry with a `profile machine` document: W0809 with the lane id; `profile machine` on `v0` (W0801); a hardware AST relabelled `machine` and back |
| Discharge | the refused edits of 6.4; `inv/step` SAT with an invariant that is true but not inductive (W0818, spurious-state note); a vacuous premise `inv = false` (W0820); `done 2 = false` (W0820 "unreachable clock count": vacuity is reported **before** the refutation of (a) that the same edit would also cause); a claim with no `inv` (no `inv/base` or `inv/step` rows, `iface` says `inv=none`); an unreachable conjunct (W0820); a certificate with one flipped literal (W0821, rejected; `a_certificate_with_one_flipped_literal_is_w0821`, `one_flipped_drat_literal_in_a_real_certificate_is_hw04`); a SAT model the evaluator does not confirm (W0821); a solver `Unknown` at one conflict (W0819) |
| Differential | the VER04w differential, extended: for every aggregate model, the evaluator, the circuit through `Concrete`, and the circuit through `Symbolic` agree on every input (exhaustive when at most 16 input bits, sampled with a fixed seed above) |
| Lock-step | `Evaluator::run_machine` on the Warrant `Ingot4Isa` against `ingot4_isa::Isa` for every opcode class, the halted state, `sp = 0, 1, 2` and, separately, `sp = 3` (where the two may differ and `inv` excludes it) |
| Depth | the Ingot-4 `step` measured depth and each field model (slice 7 acceptance, at most 48 of 64); a one-ladder `step` written the discouraged way is W0813 |
| Words | no label or detail string contains a forbidden word (7.5); a test greps every emitted string |

### 14.1 As built (slice 9)

**Where the rows live.** One table per owning crate:
`warrant-grammar/tests/machine_hostile.rs` (parser and checker codes) and
`warrant-machine/tests/hostile.rs` (discharge codes). The differential and lock-step
rows, the Ingot-4 depth row and the words row are the tests of slices 5 to 7
(`warrant-bitblast` differential and aggregate tests, `warrant-machine`
`differential.rs` and `ingot4.rs`).

**Where a row's code differs from the table as first written.** Each is pinned by the test
as built; no new code was invented. The soundness review of slice 9 corrected the table
and the normative text above to these codes, so the table and the tests now agree.

| case | first written | as built |
|---|---|---|
| 33 fields | refused (existing) | W0001 (the parser's field limit); a 9-tuple too |
| `set` with a non-literal, non-name static argument (`set<1+1>`) | W0811 | W0001, a parse error; W0811 is what a non-literal bit index in `abs` gets |
| a 10 MB source | the existing source budget | W0001 (`SourceErrorKind::SourceBytes`); `warrant-machine` reports it as `syntax` |
| a 1,100-deep chain | W0813 | W0602 (the checker's depth budget refuses first, from 65 models); a 64-model chain is the W0813 of lowering depth |
| `steps 8` over a large `step` | W0813 from the unroll | W0816 under the default limits (`steps` at most 4); with the limits raised, W0819 from the driver's AND budget; at `steps 4` an unroll past 8,192 AND nodes is W0819 too, and W0813 is the blaster's node budget |
| `abs`: a spec bit with no source | W0816 | W0301 (the arity error of the constructor comes first); the W0816 guard is a unit test over a hand-built machine, `a_hand_built_specification_bit_with_no_source_is_w0816` |

**The flipped literal.** `hw-proof`'s `TransitionSystem` has a seam,
`certificate_in_transit`, that sees the `refine` obligation's DRAT text (its main
solve, no other) on its way to the checkers (they
hold it against the unchanged CNF, so it can only make a discharge fail).
`warrant-machine` hands it through (`discharge_document_handing`):
`a_certificate_with_one_flipped_literal_is_w0821` (`warrant-machine/tests/hostile.rs`)
is W0821 end to end, and `one_flipped_drat_literal_in_a_real_certificate_is_hw04`
(`hw-proof/tests/flipped_literal.rs`) is the `solve::judge` case. The lane-gate row is
covered here for the Rust lanes only; the TypeScript lanes and the Python oracle are
slice 8.

**Steps above 4.** A phase-counter adder of 4-bit data discharges at rung `checked` at
`steps` 5 and 8 when `machine.max_steps` and `hw.max_refine_k` are both raised (and
`hw.max_conflicts`, to its ceiling of 50,000), and its sabotaged twin is W0818. With only
the checker's `steps` limit raised it is W0819; with only the driver's, W0816
(`a_claim_above_four_clocks_needs_both_limits_and_is_then_checked`).

**One gap found, not closed: #24246.** A chain of 63 models, or a 30 + 30 arm
one-ladder `step`, lowers, and then discharge refuses with W0821 (`the evaluator cannot
replay: W0703: RecursionDepthExceeded`): the evaluator's depth cap is below the
lowering's 64. It fails closed. Chains of 61, 62 and 63 models are pinned as they behave
today (`chains_next_to_the_depth_bound_as_tracked_by_24246`: ok, ok, W0821).

### 14.2 The mutation sweep, as built (slice 9)

The sweep is `ingot4-proofs/src/step_sweep.rs`, receipt
`ingot4-proofs/receipts/step-mutation.txt`, verbs `gen-step-mutation` and
`check-step-mutation` (in the program's BUILD, every edit of its catalogue, about 4
minutes on one core). That line is the only run of the whole sweep in a build, and holds
the receipt byte for byte; the program's tests check the committed receipt's document
digest, edit count, survivor count and ids. It edits the text of every model `isa_step` reaches: dual
operators (parenthesised), negated and stuck conditions, each operand of `and`/`or`
negated or stuck, a removed `not`, flipped Boolean and literal bits, moved `bit` indices
and `extract` windows, exchanged arguments, each parameter or field replaced by every
other in scope of its type, and each call made to every other model of the same
signature. Exchanging the branches of an `if` is the same function as negating the
condition and is not a second edit; a call that would recurse is not an edit. A form with
no edit in a reached model is an error, never a skip: a `match`, a list, a quantifier,
unary `-`, a projection, a binary operator with no dual listed here, or a `bits`, `bit` or
`extract` whose width or index is not a literal. **Not covered:** the builtin operators
(`bit_xor` for `bit_and` or `bit_or`, the width of `zext`). For each edit:

1. The front end. Only W0301 is **ill-typed**; any other refusal is a survivor.
2. A miter of the original and edited `isa_step`, lowered over the same variables by
   `warrant-bitblast` and solved by `cdcl-sat`, every UNSAT checked by `drat-check`:
   on every input (`sat-equal`), where `isa_inv` holds (`inv-equal`), and also where
   the second byte is 0 unless the original `two_byte` holds (`ext-equal`). UNSAT is
   only a candidate: the edited document is then **discharged in full**, and the edit is
   equivalent only if that accepts it. W0818 is a catch by the claim.
3. Otherwise the solver's witness, confirmed by the evaluator, is replayed against the
   edited document's own claim; if that does not fail there, the edited document is
   discharged in full, and W0818 is a catch by the claim.
4. Otherwise, **only if that discharge answered `ok` or W0820**, the witness is run on the
   CPU netlist at `W = 12`, which must first agree with the unedited `step` at that point. A
   difference is a catch by the netlist. `ok` (the claim accepts the edit) and W0820 (the
   claim is vacuous under it) are verdicts about the edited document.
5. Anything else is a survivor and fails the sweep: a solver model the evaluator does not
   confirm, a budget that ran out, and any other discharge code (W0813, W0819, W0821, a
   parse error, an unknown code). A tool that faulted or ran out of budget gave no verdict,
   so the netlist is not asked and cannot turn it into a catch.

Every catch carries rung `tested`: it is a confirmed concrete run.

| edits of the catalogue | well-typed | ill-typed | caught by the claim | of which only by full discharge | caught by the netlist | `sat-equal` | `inv-equal` | `ext-equal` | survivors |
|---|---|---|---|---|---|---|---|---|---|
| 5,730 | 5,674 | 56 | 5,599 | 57 | 60 | 13 | 2 | 0 | 0 |

**Why the full discharge.** Equivalence of `isa_step` is not equivalence of the
document: `two_byte` also feeds `done1` and `fetch_only`, and five of its edits leave
`step` unchanged and refute the claim. The netlist is needed because the two machines
share helper models (11.4, item 1): for edits of them the claim can accept. 59 of the 60
netlist catches are such; the other (`two_byte/0/dual`, which makes `two_byte` constantly
false) is refused by the discharge with W0820, an unreachable clock count, which is not a
counterexample, and the receipt says so.

**A deviation from #21625, for the owner to decide.** The issue asks that each edit be
caught or shown equivalent "by the same engine". The 60 netlist catches are not: each is
one point compared by `hnl-aig`'s `step64` on the CPU netlist, rung `tested`, not the
Warrant engine and not a statement over all inputs. A claim catch at a point is likewise
the evaluator on one witness, not a discharge of that edit (every 64th is also discharged
in full, and each sample must be exactly W0818). Discharging all 5,599 in full, or a
netlist refinement claim per edit, is what "the same engine" would cost.

The totals count this catalogue of edits, not all possible specification faults.
Bounds: 8,192 edits (more is an error), 10,000 conflicts per solve, 200,000 AND nodes
per miter.

## 15. Owner decisions and what remains open

The eight questions of the first draft were decided on 2026-12-15 and are decisions
13 to 19 of section 1: published `refines` (Q1), the profile boundary (Q2, decision
1 and 10), generalising the driver (Q3), the diagnostic split (Q4), no arrays (Q5),
Mealy outputs deferred (Q6), one follow-up PR (Q7), `bounded(N)` not specified (Q8).

What remains open, for the slices and not for the owner:

1. **The exact `TransitionSystem` trait shape** (7.2). The fields are listed; the
   method signatures are slice 6a's, constrained by "every committed Ingot-4 receipt
   byte-identical".
2. **Shared-model detection** (7.5, `shared=`) is by the call graph of the two
   `step` models; whether `ext`, `done`, `obs` and `abs` helpers count is slice 6b's
   to decide, and the safe default is that they do not.
3. ~~The lowering depth of the Ingot-4 `step` is estimated, not measured.~~ Measured in
   slice 7: 32 of 64 for the ISA `step` and 25 for the micro-architecture's (11.4).
   Decision 16 stands.

## 16. Amendments to other specifications

Required by this document, in the pattern of VER18 section 15. **None is made by
the commit that introduced this document**; they rode in the one follow-up PR after
#21591 merged (decision 18), which is #21626 (see the note below the table).

| Document | Section | Amendment |
|---|---|---|
| VER04w | 3.6 | `set` joins the reserved names (W0810) in a hardware document |
| VER04w | 4.4 | the reserved block `W0814` to `W0819` is assigned to VER04y; `W0820` and `W0821` extend it |
| VER04w | 8.4, 8.2 | aggregates of `Bool`/`Bits<N>` are blastable; ports are `<param>.<path>`; `Val<V>` |
| VER04w | 12 | `max_input_bits` is per profile: 64 / 160 for `hardware`, 256 / 512 for `machine`, selected from `file.profile` in `BlastLimits::validate` |
| VER04w | 13.3 | `Sabotaged<B>` is test-only today; discharge uses it as an added control (7.4) |
| VER04w | 14, 15, 16.2 | slice 6 is VER04y section 3 (a pointer line); 15 row 3 and 15.1 refreshed |
| VER04i | diagnostic registry | `W0814` to `W0821` assigned to VER04y |
| VER18 | 5.6, 14.5, new 14.x | the `refine` driver is generalised over a `TransitionSystem`; obligations (e) and `init`; `Rst`, `Inv`/`Boundary` minima and the second-form citation are properties of the netlist system; the Ingot-4 receipts byte-identical |
| VER18 | 8.6, 9.2 | the two Warrant labels of 7.5; the ids `tcb.warrant.lowering-agrees` and `gate.isa-model.warrant-matches-rust`; `gate.isa-model.rust-not-warrant` unchanged |
| VER29 | 3.2 | a second lookup, `code/specs/hardware/<package>.warrant` keyed on `refines <claim>:`; error if both define the package; existence-only reader |
| ING00 | 6.4 | a pointer to 12.1: the contract id stays open until #20812 |

**Applied in #21626** (docs only; nothing here is implemented). Every row above is
applied except as noted: VER04w 3.6 (`set`), 4.4 (W0814 to W0821 assigned), 8.2 and
8.4 (aggregate ports `<param>.<path>`, `Val<V>`, blastable aggregates), 12
(`max_input_bits` per profile), 13.3 (`Sabotaged` used as an added control), the
slice 6 pointer in the header, 14, 15 rows 1 and 3, 15.1 and 16.2; VER04i registry
row `W0814` to `W0821`; VER18 5.6, 14.5 and new 14.7, 8.6 and 9.2; VER29 3.2; ING00
6.4. Deferred: none. Two small additions beyond the table's wording: VER18 14.7 is
where the "new 14.x" landed, and the VER29 row also states the identifier-grammar
check of 9.1.

## 17. Status words

This document uses the labels of VER04h, VER04w 17 and VER18 2.4 and uses them narrowly.

* **`exhaustive`**: evaluator and circuit agree over the whole input domain of a model of
  at most 16 input bits (VER04w 13), or an enumeration of a machine small enough to enumerate.
* **`tested`**: the lock-step run of the Warrant ISA machine against the Rust model; any
  sampled run.
* **`checked`**: a `refines` row whose SAT refutation was replayed by `drat-check`. The
  strongest word any part of this profile can claim.
* **`bounded(N)`**: reserved, for a future `bmc` row; never printed as `checked`.
* **`proved`** and **`verified`** are never used by this document or by anything built from it.

Nothing in slice 1 is `checked`: it is a specification. The first `checked` row is slice 6b,
on a two-clock adder; the first on Ingot-4 is slice 7.
