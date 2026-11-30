# ADL prelude

This crate generates the initial ordered ADL core files as canonical PIF text.
`generate` defines polymorphic `Adl.ite.{u}`. `generate_nat` adds
`Adl.Nat.beq`, recursively comparing both natural numbers and defining the
four constructor equations as kernel-checked theorems. The latter does not
claim universal `Adl.Nat.beq_spec` reflection.

`generate_int` produces `Adl.Int.beq` and its four constructor equations from
one to 64 nonempty caller-supplied prefix files. It imports those exact bytes
in order; the caller and ordinary PIF reader select and verify the chain. The
committed `adl-int.pif` candidate is the exact three-file B3 output and has a
byte-for-byte regeneration test. It does not claim universal
`Adl.Int.beq_spec` reflection.

The package has a `#[cfg(test)]` Stage A1 preparation for `Adl.Int.subNatNat` and
`Adl.Int.neg` with their seven immediate constructor equations. Tests build an
ephemeral file over the exact B4 prefix and check it with the ordinary reader
and kernel. This preparation has no public arithmetic API or stable PIF file;
the complete additive layer is emitted only after `add` and `sub` are included.
It remains local preparation: no producer or artifact is published before the
exact B4 members are integrated and the checks are rerun against them.

Each generator accepts the exact bytes of the preceding prefix files and hashes
them into ordered imports. The repository CLI retains its one-path mode for
`adl.core`; `--nat` takes the PIF prelude and `adl-core.pif`, while `--int`
takes the prelude, core, and Nat files. The fixtures are checked in at
`code/specs/data/pif/`; integration tests check exact regeneration, ordered
imports, kernel acceptance, and printer round trips.
The exact bare `--nat` token with no prefix files returns usage, even when a
valid PIF file named `--nat` is in the current directory. Use `./--nat` to keep
that file available through the one-path mode. Use `./--int` to address a file
literally named `--int`; unknown mode names remain ordinary filenames.

Run the package tests from `code/packages/rust` with:

```sh
cargo test -p adl-prelude
cargo run -q -p adl-prelude -- ../../specs/data/pif/prelude.pif > ../../specs/data/pif/adl-core.pif
cargo run -q -p adl-prelude -- --nat ../../specs/data/pif/prelude.pif ../../specs/data/pif/adl-core.pif > ../../specs/data/pif/adl-nat.pif
cargo run -q -p adl-prelude -- --int ../../specs/data/pif/prelude.pif ../../specs/data/pif/adl-core.pif ../../specs/data/pif/adl-nat.pif > ../../specs/data/pif/adl-int.pif
```

The full ADL core helper list remains pending; the constructor equations do not
complete the universal Nat or Int equality reflection theorem. The candidate
fixture and CLI do not add an allow-list pin or signature.
