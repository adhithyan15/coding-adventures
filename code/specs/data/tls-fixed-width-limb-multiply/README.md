# TLS fixed-width limb multiplication oracle evidence

This directory defines the compact F03e2 evidence corpus for the mathematical
contract in [`tls-fixed-width-limb-multiply.md`](../../tls-fixed-width-limb-multiply.md).
It is oracle validation only: no candidate implementation or public API is
called here, and no proof or timing claim is made.

`cases.json` pins the supported widths, operation domains, deterministic
generators, explicit edge vectors, invalid argument labels, and receipt
digests. This README specifies the receipt encoding. The fixture describes
generated cases rather than storing a row for each tuple. The oracle runner
must compare every generated case using two
independent calculations: a direct arbitrary-precision integer equation
(`a * b`, plus the addend and incoming carry for MAC), and a separately written
shift-and-add checker that never performs a direct multiplication. The
fixture is accepted only when both calculations agree for every enumerated or
sampled case and the canonical input/output digests match the pinned receipts.

All limb operands, widths, and output limbs in the fixture use canonical base
10 strings: `0` is the sole spelling of zero; positive values have no sign or
leading zero; negative values have one leading `-` and no leading zero. This
keeps 64-bit values lossless for consumers whose JSON number type is binary64.
Seeds are fixed-width 16-digit lowercase hexadecimal strings prefixed by
`0x`. Counts are JSON integers. Receipt input rows are UTF-8 lines
`operation|width|a|b|addend|carry_in\n`; absent MAC-only fields are the
literal `-`. Output rows are
`operation|width|lo|hi_or_carry_out\n`. Digests are SHA-256 over each
operation/width stream, independently for inputs and expected outputs.

The required domains are:

| Operation | Width | Cases | Generation |
|---|---:|---:|---|
| wide product | 4 | 256 | all `(a,b)` pairs |
| wide product | 8 | 65,536 | all `(a,b)` pairs |
| wide product | 32, 64 | 4,352 each | 256 boundary grid + 4,096 seeded tuples |
| multiply-accumulate | 4 | 65,536 | all `(a,b,addend,carry_in)` tuples |
| multiply-accumulate | 8 | 4,352 | 256 four-field edge Cartesian tuples + 4,096 seeded tuples |
| multiply-accumulate | 32, 64 | 4,352 each | 256 boundary tuples + 4,096 seeded tuples |

The counts and seeds live in `cases.json`; the runner validates their exact
widths and counts. Boundary values are generated from the expressions below
by the runner, so the fixture has no second copy of the grid. For width `w`,
let `B=2^w`; the 8-bit MAC edge set is `(0, 1, B-2, B-1)`. For the 32/64-bit
boundary grid, `values` is `(0, 1, 2, 3, B/4-1, B/4, B/4+1, B/2-1, B/2,
B/2+1, 3B/4-1, 3B/4, 3B/4+1, B-3, B-2, B-1)`, with integer division.
For the wide product boundary grid, for `i` from zero to `boundary_count-1`, use
`a=values[i mod 16]`, `b=values[floor(i/16)]`. The multiply-accumulate grid
uses those `a` and `b` indices, then `addend=values[(5*i+floor(i/16)) mod 16]`
and `carry_in=values[(7*i+3*floor(i/16)) mod 16]`.

Seeded tuples use SplitMix64: update state by adding
`0x9e3779b97f4a7c15` modulo `2^64`; then apply xor-right-shift/multiply steps
with `0xbf58476d1ce4e5b9` at shift 30 and `0x94d049bb133111eb` at shift 27,
reducing each product modulo `2^64`, and finish with xor-right-shift by 31.
The exact seeds are in the fixture. Sample counts count generated rows;
repeats are allowed and do not make the domain exhaustive. F03e2 validates the
oracle/checker and these finite domains; F03e3 owns replay through the Rust
public operations.

The runner expands the fixture's symbolic invalid value `B` to `2^width`,
then checks each invalid argument label independently for `-1` and `B` in
its unbounded source model. This is validation of the mathematical input
domain and makes no promise about any future Rust parameter type.
Observed-result controls keep expected values
pinned while swapping low/high outputs, omitting the MAC addend, or truncating
a full-limb incoming carry to its low bit. Each control uses a witness for
which that exact mutation changes the output.

The stand-alone runner ships with F03e2, but repository package/CI integration
is staged with F03e3. From the repository root, run:

```bash
python3 code/specs/data/tls-fixed-width-limb-multiply/oracle.py --check
```

`--check` recomputes the direct oracle and shift/add checker for every domain,
checks exact counts and pinned digests, validates edge and invalid-input
controls, and leaves `cases.json` unchanged. `--print-receipts` prints
recomputed counts and digests for deliberate fixture review.
