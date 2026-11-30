# ADL prelude

This crate generates the first append-only ADL prelude layer, `adl.core`, as
canonical PIF text. This first slice defines only `Adl.ite.{u}` from VER33
§5.4. Its result type is an explicit argument, so one definition works for
`Bool`, `Nat`, and every other type in a universe.

The generator accepts the preceding PIF layer's bytes and hashes them into the
import chain. The repository CLI takes a path to those bytes; the committed
fixture imports the exact PIF prelude. Its output is checked in at
`code/specs/data/pif/adl-core.pif`; the integration test fails if the fixture
drifts or the kernel rejects it.

Run the package tests from `code/packages/rust` with:

```sh
cargo test -p adl-prelude
cargo run -q -p adl-prelude -- ../../specs/data/pif/prelude.pif > ../../specs/data/pif/adl-core.pif
```

This slice does not implement the remaining ADL core helpers.
