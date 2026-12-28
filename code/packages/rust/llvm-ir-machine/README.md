# llvm-ir-machine

A strict in-repo machine for the textual LLVM IR that `iir-to-llvm` writes
(LANG110, milestone M5, first slice; issue #23611). It parses the `.ll`, checks
it, and interprets it, stopping at the first thing LLVM does not define.

## Where it fits

```text
IIR ──iir-to-llvm──▶ .ll ──┬──▶ clang ──▶ native program      (real/clang)
                           └──▶ llvm-ir-machine               (sim/llvm)
```

The machine needs no LLVM installed, and it sees what a compiler hides: a
division by zero, an uninitialised load, an out-of-bounds or misaligned
access, a shift past the width.

## Use

```rust
use llvm_ir_machine::{load, Host, Limits};

let loaded = load(ll_text)?;                       // parse and check everything
let report = loaded.run("main", &[], Host { stdin, stdout, stderr },
                        Limits { steps: 1_000_000, memory: 1 << 24, frames: 1000 });
println!("{:?}", report.outcome);                  // Returned | Aborted | Trapped | Ub | …
```

## What it models

- The instruction forms in `FORMS` (every one has a test).
- Types `i1 i8 i16 i32 i64 double ptr void`, arrays and structs of them.
- Load checks: one terminator per block, types, `phi` edges, SSA dominance,
  call signatures, the pinned triple `x86_64-unknown-linux-gnu`.
- Memory with a provenance per object, and per-byte unwritten and poison marks.
  Each object sits at exactly its ABI alignment (a `[N x i8]` at an odd
  address), and a stored pointer keeps its provenance until its bytes are
  overwritten.
- The external functions in `shims::SHIMS`, each with an exact signature. The
  C runtime sources they model are pinned by digest.

## What it refuses

Anything else is `Unmodelled`: other flags (`nsw`, `nuw`, `exact`, fast-math),
`float`, `undef`, `switch`, attributes, Windows constructors, and the calls
`llvm.sin/cos/log/exp.f64`, `atan`, `tan`, `pow` (their last bit is the C
library's) and the collector diagnostics. So is a `printf` format other than
`%lld`. Valid LLVM the back end
does not write, such as `icmp` on `ptr` or an aggregate `load`, is
`Unmodelled`, not rejected; so is an entry point that returns a pointer or an
aggregate.

An instruction that follows a terminator with no label between starts an
implicitly numbered block, as in LLVM; nothing can branch to it. In a function
that also writes numbered names it is `Unmodelled`.

A `void @main` returns no exit status: the machine reports
`Ub(NoExitStatus)` and does not answer 0 for the register's leftover.

## Limits

A budget that runs out is `Outcome::Limit`, never a pass:

| `Limit` | what ran out |
|---|---|
| `Steps` | the step budget |
| `Frames` | the call depth |
| `Heap` | the memory ceiling, refusing an allocator-shim request |
| `Memory` | the memory ceiling otherwise: a global, a frame, an `alloca`, the machine's bookkeeping; also a size the host cannot provide |

This machine never collects, so `Heap` says nothing about a back end that does
(LANG110 SM30). `Memory` and the others are the program's own doing. The split
is by the charge that failed, not by what filled the ceiling: a program whose
heap leaves no room for its next frame ends in `Memory`.

## Known limits

- A pointer copied byte by byte or as an integer comes back without
  provenance, and is checked like an `inttoptr` result.
- `inttoptr` checks only that the address is inside a live object, which is
  weaker than LLVM's provenance rules.
- Uninitialised loads are treated as poison: reported where the value is
  observed, not at the load.
- A NaN that arithmetic makes is x86-64's (sign bit set), and LangRef leaves
  those bits open: `clang` folding literal operands makes the other one. A
  program that observes a new NaN's sign or payload can pass here and differ
  there.
- Passing here shows the IR is well formed and, on the inputs run, computes
  its answer without undefined behaviour this model detects. It says nothing
  about LLVM's code generation: `real/clang` covers that.
