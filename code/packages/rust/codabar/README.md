# codabar

A Codabar (1D barcode) encoder. It turns text into symbols, bar/space runs and
a `PaintScene`.

## Where it fits

```text
  text -> codabar -> barcode-layout-1d -> paint-instructions -> a paint backend
```

`barcode-1d` calls this crate for its `codabar` symbology.

## Alphabet

- Body: `0123456789-$:/.+`
- Guards: `A` `B` `C` `D` (lowercase is read as uppercase), first and last only

If the data already begins and ends with a guard it is used as typed. Otherwise
the `start` and `stop` options wrap it; each defaults to `A` and must be exactly
one guard. Anything else, including any non-ASCII character, is an `Err`.

## Usage

```rust
use codabar::{encode_codabar, normalize_codabar};

assert_eq!(normalize_codabar("40156", Some("B"), Some("D")).unwrap(), "B40156D");
assert_eq!(encode_codabar("40156", None, None).unwrap().len(), 7);
assert!(encode_codabar("40é56", None, None).is_err());
```

## Testing

`cargo test` runs the unit tests, and `tests/properties.rs` runs a seeded
property test and a guarded fuzz campaign from `test-bootstrap` over arbitrary
Unicode input.
