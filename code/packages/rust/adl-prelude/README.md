# ADL prelude

This crate generates the initial ordered ADL core files as canonical PIF text.
`generate` defines polymorphic `Adl.ite.{u}`. `generate_nat` adds
`Adl.Nat.beq`, recursively comparing both natural numbers and defining the
four constructor equations as kernel-checked theorems. The latter does not
claim universal `Adl.Nat.beq_spec` reflection.

`generate_int` produces an in-memory candidate for `Adl.Int.beq` and its four
constructor equations from one to 64 nonempty caller-supplied prefix files.
It imports those exact bytes in order; the caller and ordinary PIF reader
select and verify the chain. This preparation adds no committed Int fixture or
CLI mode and does not claim universal `Adl.Int.beq_spec` reflection.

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

Run the package tests from `code/packages/rust` with:

```sh
cargo test -p adl-prelude
cargo run -q -p adl-prelude -- ../../specs/data/pif/prelude.pif > ../../specs/data/pif/adl-core.pif
cargo run -q -p adl-prelude -- --nat ../../specs/data/pif/prelude.pif ../../specs/data/pif/adl-core.pif > ../../specs/data/pif/adl-nat.pif
```

The full ADL core helper list remains pending; the constructor equations do not
complete the universal Nat equality reflection theorem.
