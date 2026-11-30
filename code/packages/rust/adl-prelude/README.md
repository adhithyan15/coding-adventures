# ADL prelude

This crate generates the initial ordered ADL core files as canonical PIF text.
`generate` defines polymorphic `Adl.ite.{u}`. `generate_nat` adds
`Adl.Nat.beq`, recursively comparing both natural numbers and defining the
four constructor equations as kernel-checked theorems. The latter does not
claim universal `Adl.Nat.beq_spec` reflection.

Each generator accepts the exact bytes of the preceding prefix files and hashes
them into ordered imports. The repository CLI retains its one-path mode for
`adl.core`; `--nat` takes both the PIF prelude and `adl-core.pif` paths. The
fixtures are checked in at `code/specs/data/pif/adl-core.pif` and
`code/specs/data/pif/adl-nat.pif`; integration tests check exact regeneration,
ordered imports, kernel acceptance, and printer round trips.
The exact bare `--nat` token with no prefix files returns usage, even when a
valid PIF file named `--nat` is in the current directory. Use `./--nat` to keep
that file available through the one-path mode. Unimplemented future mode names
such as `--int` remain ordinary filenames until their modes are introduced.

## In-memory Nat proof helpers

`generate_proof_helpers` accepts an ordered slice of exact preceding PIF bytes and returns a
proof-side PIF file in memory. For the initial Nat meaning base, pass the prelude, core, and Nat
files in that order. The output imports all three and contains exactly these theorem declarations:

- `AdlProof.false_ne_true`
- `AdlProof.succ_congr`
- `AdlProof.nat_beq_self`

The producer enforces the reader's 64-import ceiling and rejects an empty base, an over-limit
prefix, or the first empty prefix member. This is unsigned proof preparation. It emits no Claim,
goal record, committed PIF fixture, CLI route, allow-list entry, signature, or certificate; the
three helpers do not establish `Adl.Nat.beq_spec` or complete ADL-004a/G-M1. Tests generate the
file from the existing three candidate inputs, pin its SHA-256, then read it and independently
check theorem types and empty assumption footprints.

Run the package tests from `code/packages/rust` with:

```sh
cargo test -p adl-prelude
cargo run -q -p adl-prelude -- ../../specs/data/pif/prelude.pif > ../../specs/data/pif/adl-core.pif
cargo run -q -p adl-prelude -- --nat ../../specs/data/pif/prelude.pif ../../specs/data/pif/adl-core.pif > ../../specs/data/pif/adl-nat.pif
```

The full ADL core helper list remains pending; the constructor equations do not
complete the universal Nat equality reflection theorem.
