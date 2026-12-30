# iir-int-oracle

Independent integer-operation oracle for IIR engines: the observable contract
for `add`/`sub`/`mul`/`neg`/`div`/`mod`/`shl`/`shr` that every engine
(`vm-core`, `jit`, each `iir-to-*` backend, the fake VM, the fake backend) is
measured against.

## Why it exists

P0 [#22826](https://github.com/adhithyan15/coding-adventures/issues/22826):
`vm-core`'s legacy handlers used plain `+ - * -` on `i64`, so debug builds
panicked while release builds silently wrapped. The deeper disease is
circular agreement — engines checked against each other, so two engines
sharing a bug agreed and hid it. This crate breaks the circle: it shares no
code with any engine (not even `vm-core`'s `int_ops.rs`), is derived from the
same contract text ([`iir-int-ops.warrant`](../../specs/iir-int-ops.warrant)),
and the conformance gate asserts implementation and oracle agree.

## What is in it

- `lib.rs` — `Op`, `Width`, `Outcome`, and `eval`: the contract as a total,
  panic-free function.
- `corpus.rs` — the per-op corpus: boundary layer plus the exhaustive `u8`
  cross product (every `(a, b)`, every op, amounts `-2..=70` for shifts).
- `fake.rs` — test doubles: `FakeVm` (the harness smoke test) and
  `FakeBackend` (records its lowering trace, then interprets it through the
  oracle — the two phases of a real backend, minus a real target).
- `check.rs` — `EngineAdapter` + `check_engine`: run any engine over any
  corpus layer and get back every divergent cell.

## Quick start

```rust
use iir_int_oracle::{EngineAdapter, Outcome, check_engine};
use iir_int_oracle::corpus::{Cell, full_corpus};

struct Mine;
impl EngineAdapter for Mine {
    fn name(&self) -> &'static str { "mine" }
    fn run_cell(&mut self, cell: &Cell) -> Outcome {
        // ... run one cell on the engine under test ...
        # Outcome::TrapOverflow
    }
}

let mismatches = check_engine(&mut Mine, &full_corpus());
assert!(mismatches.is_empty());
```

Engines whose error taxonomy is richer than the oracle's must map *down*
losslessly: any trap that is not identifiably overflow or div-zero is a
mismatch (reported, never coerced to fit).
