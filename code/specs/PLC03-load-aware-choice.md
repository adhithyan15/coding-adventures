# PLC03 — `load-aware-choice`

Parent: [PRN00](PRN00-composable-print-stack.md). Used with
[PLC01](PLC01-rendezvous-hash.md) or [PLC00](PLC00-consistent-hash-ring.md).
Status: **build**, milestone 3.

## Purpose and layer

Hashing alone ignores how busy members are. These pure functions pick among
candidates using loads the caller supplies. They never measure anything.

## API

```rust
pub struct Candidate { pub id: u32, pub load: u64, pub weight: u16 }  // weight 0: never chosen
pub fn least_loaded(c: &[Candidate]) -> Option<u32>;
pub fn power_of_two_choices(c: &[Candidate], random: &mut dyn FnMut() -> u64) -> Option<u32>;
/// First in preference order whose load is below its cap.
pub fn bounded_load(ranked: &[Candidate], factor_per_mille: u32)
    -> Result<Option<u32>, ChoiceError>;
pub enum ChoiceError { FactorBelowOne }
```

- `least_loaded`: smallest `load / weight`, compared by cross-multiplication in
  `u128`; ties go to the earlier candidate.
- `power_of_two_choices`: two **distinct** positive-weight candidates drawn from
  the injected source (no rejection loop: draw `i` in `0..n` and `j` in
  `0..n-1`, skipping `i`), then the less loaded of the two.
- `bounded_load`: with `M` the total load, `W` the total weight and `c` the
  factor, `cap_i = ceil(c * (M + 1) * w_i / W)`; return the first candidate with
  `load < cap_i`. For `c >= 1` such a candidate always exists: if every
  `load_i >= cap_i >= (M + 1) * w_i / W`, the loads would sum to at least
  `M + 1`, which contradicts their sum being `M`. So `None` only when there is no
  positive-weight candidate. Zero-weight candidates' loads are not counted.

## Build facts

`no_std`, no `alloc`, `#![forbid(unsafe_code)]`, no dependencies.
`required_capabilities.json`: `[]`. Randomness is a parameter (tests pass
`rng`). No fake; a hostile random source (constant, maximum) is a test input.

## Properties and tests

| ID | Property | Mutant |
|---|---|---|
| LC-P1 | `least_loaded` has no candidate with a strictly smaller ratio | compares loads ignoring weight |
| LC-P2 | power of two always compares two distinct candidates when `n >= 2` | allows `i == j` |
| LC-P3 | `bounded_load` returns a candidate below its cap, and the first such | returns the last |
| LC-P4 | for factor at least 1000 and any positive weight, the result is `Some` | `floor` for `ceil` |
| LC-P5 | placing 10,000 items one at a time with `bounded_load` over a fixed preference list keeps every load at or below its cap | cap uses `M` for `M + 1` |

E4: random candidate sets against a naive big-integer model, 200,000. Hostile:
`load = u64::MAX`, maximum weights and factor (wide or saturating arithmetic,
never wrap), empty slice, one candidate. E5: LC-P4 is a Warrant candidate with a
DRAT-checked bounded miter as fallback. Coverage 95%.
