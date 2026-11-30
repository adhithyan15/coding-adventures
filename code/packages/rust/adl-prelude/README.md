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

The complete additive candidate is available in memory from
`generate_int_additive`, which takes exactly four ordered B4 byte slices and
emits the definitions for `Adl.Int.subNatNat`, `Adl.Int.neg`, `Adl.Int.add`,
and `Adl.Int.sub`, together with their twelve immediate equations. The D/neg
builders first existed as the private, test-only A1 preparation; A2 enables
those same builders and adds addition and subtraction. Tests independently
check all equations with the reader and kernel. No stable additive PIF fixture
or CLI mode is published by this producer stage; publication waits until the
exact B4 members are integrated and the checks pass against them.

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
