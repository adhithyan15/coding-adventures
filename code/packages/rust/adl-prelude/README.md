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

The additive layer is available from `generate_int_additive`, which takes
exactly four ordered B4 byte slices and emits the definitions for
`Adl.Int.subNatNat`, `Adl.Int.neg`, `Adl.Int.add`, and `Adl.Int.sub`, together
with their twelve immediate equations. The committed
`adl-int-additive.pif` fixture is the exact output for the ordered prelude,
core, Nat, and Int files. The CLI's `--int-additive` mode takes those four
files in that order; tests check byte-for-byte output and validate the layer
with the reader and kernel. These constructor equations do not claim universal
`Adl.Int.beq_spec` reflection.

Each generator accepts the exact bytes of the preceding prefix files and hashes
them into ordered imports. The repository CLI retains its one-path mode for
`adl.core`; `--nat` takes the PIF prelude and `adl-core.pif`, `--int` takes the
prelude, core, and Nat files, and `--int-additive` takes the prelude, core,
Nat, and Int files. The fixtures are checked in at
`code/specs/data/pif/`; integration tests check exact regeneration, ordered
imports, kernel acceptance, and printer round trips.
The exact bare shipped mode tokens `--nat`, `--int`, and `--int-additive`
return usage when their required prefix arguments are missing, even if a valid
PIF file with that name is in the current directory. Use `./--nat`, `./--int`,
or `./--int-additive` to address files literally named after those modes;
unknown and unshipped future mode names remain ordinary filenames.

The library also exposes `generate_int_multiplicative` for an in-memory
candidate over a caller-supplied five-file prefix. Its candidate contains the Nat and
Int multiplication definitions with their six checked constructor equations.
The reader and tests verify whether the ordered imports match B5. This producer
preparation has no committed fixture or CLI mode yet; it does not add a trust
pin or release authorization.

Run the package tests from `code/packages/rust` with:

```sh
cargo test -p adl-prelude
cargo run -q -p adl-prelude -- ../../specs/data/pif/prelude.pif > ../../specs/data/pif/adl-core.pif
cargo run -q -p adl-prelude -- --nat ../../specs/data/pif/prelude.pif ../../specs/data/pif/adl-core.pif > ../../specs/data/pif/adl-nat.pif
cargo run -q -p adl-prelude -- --int ../../specs/data/pif/prelude.pif ../../specs/data/pif/adl-core.pif ../../specs/data/pif/adl-nat.pif > ../../specs/data/pif/adl-int.pif
cargo run -q -p adl-prelude -- --int-additive ../../specs/data/pif/prelude.pif ../../specs/data/pif/adl-core.pif ../../specs/data/pif/adl-nat.pif ../../specs/data/pif/adl-int.pif > ../../specs/data/pif/adl-int-additive.pif
```

The full ADL core helper list remains pending; the constructor equations do not
complete the universal Nat or Int equality reflection theorem. The candidate
fixture and CLI do not add an allow-list pin or signature.
