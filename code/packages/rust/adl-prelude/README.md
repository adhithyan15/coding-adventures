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
prelude, core, and Nat files, `--int-additive` takes the prelude, core, Nat,
and Int files, and `--int-multiplicative` takes those five files through the
additive layer, while `--order` takes the six-file B6 prefix. The fixtures are
checked in at
`code/specs/data/pif/`; integration tests check exact regeneration, ordered
imports, kernel acceptance, and printer round trips.
The exact bare shipped mode tokens `--nat`, `--int`, `--int-additive`,
`--int-multiplicative`, and `--order` return usage when their required prefix
arguments are missing, even if a valid PIF file with that name is in the
current directory. Use a `./` prefix to address files literally named after
those modes; unknown and unshipped future names such as `--core-support` remain
ordinary filenames.

`generate_int_multiplicative` adds `Adl.Nat.mul` and `Adl.Int.mul` with their
six immediate constructor equations over the exact five-file B5 prefix. The
committed `adl-int-multiplicative.pif` fixture is the exact API output, and
`--int-multiplicative` reads the prelude, core, Nat, Int, and additive files in
that order. Tests validate the output against the reader and kernel; the layer
does not claim multiplication laws or a trust pin.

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
`generate_order` accepts the exact six-file B6 prefix and builds the complete
Nat/Int comparison candidate in memory. It emits `Adl.Nat.ble`/`blt` and
`Adl.Int.le`/`lt`, with their immediate equations. The committed
`adl-order.pif` fixture is the known-answer output for those six files, and
`--order` reads the complete B6 prefix in that order. Go build-tool routes the
exact fixture path to the package's reader/printer tests.

Unit tests also contain a private, in-memory `adl-order-preparation 0.1`
candidate for `Adl.Nat.ble` and `Adl.Nat.blt`, using the exact six B6 files.
The tests independently check both signatures and all six equations, the
structured declaration names and kinds, empty footprints, eleven ground cases,
reader acceptance, and printer round trip. Wrong prefixes, reordered imports,
and a false reflexivity claim are rejected. This test-only preparation emits
no Nat-only stable PIF file, CLI mode, or repository-input route.
The public order candidate is separately checked against independent types for
all eighteen declarations, all twenty-seven Nat and signed Int grounds, empty
footprints, and three false universal equations that the kernel must reject.

## In-memory Nat reflection directions

`generate_nat_beq_reflection_helpers` accepts the exact ordered prefix, including the shared
proof-helper file, and emits only `AdlProof.Nat.beq_sound` and
`AdlProof.Nat.beq_complete` as unsigned `ProofSide` theorems. The producer retains the shared
64-import and nonempty-prefix bounds and has no committed fixture or CLI route. Its tests build
the four-input prefix in memory from the existing prelude, core, Nat, and generated helper bytes;
they pin the output SHA-256 and independently check both full universal theorem types.

This direction file does not pair the proofs into `Adl.Nat.beq_spec` or create a Claim. The
short local chain checks the derivations only; an E7 Claim consumer must regenerate against its
complete exact signed base, including the reviewed model and optional axioms file. This does not
establish G4, ADL-004a completion, source equivalence, a signature, or authorization.

Run the package tests from `code/packages/rust` with:

```sh
cargo test -p adl-prelude
cargo run -q -p adl-prelude -- ../../specs/data/pif/prelude.pif > ../../specs/data/pif/adl-core.pif
cargo run -q -p adl-prelude -- --nat ../../specs/data/pif/prelude.pif ../../specs/data/pif/adl-core.pif > ../../specs/data/pif/adl-nat.pif
cargo run -q -p adl-prelude -- --int ../../specs/data/pif/prelude.pif ../../specs/data/pif/adl-core.pif ../../specs/data/pif/adl-nat.pif > ../../specs/data/pif/adl-int.pif
cargo run -q -p adl-prelude -- --int-additive ../../specs/data/pif/prelude.pif ../../specs/data/pif/adl-core.pif ../../specs/data/pif/adl-nat.pif ../../specs/data/pif/adl-int.pif > ../../specs/data/pif/adl-int-additive.pif
cargo run -q -p adl-prelude -- --int-multiplicative ../../specs/data/pif/prelude.pif ../../specs/data/pif/adl-core.pif ../../specs/data/pif/adl-nat.pif ../../specs/data/pif/adl-int.pif ../../specs/data/pif/adl-int-additive.pif > ../../specs/data/pif/adl-int-multiplicative.pif
cargo run -q -p adl-prelude -- --order ../../specs/data/pif/prelude.pif ../../specs/data/pif/adl-core.pif ../../specs/data/pif/adl-nat.pif ../../specs/data/pif/adl-int.pif ../../specs/data/pif/adl-int-additive.pif ../../specs/data/pif/adl-int-multiplicative.pif > ../../specs/data/pif/adl-order.pif
```

The full ADL core helper list remains pending; the constructor equations do not
complete the universal Nat or Int equality reflection theorem. The candidate
fixture and CLI do not add an allow-list pin or signature.
