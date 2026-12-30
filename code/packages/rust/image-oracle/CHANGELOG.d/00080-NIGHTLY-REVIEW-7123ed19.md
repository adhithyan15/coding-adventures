## [Unreleased] - nightly review fixes (image-oracle)

- `judge` takes a `Validity`. For unknown validity, damage in the reference's
  eyes must be refused or flagged; a clean accept is `false-accept`.
- `Reference::DamagedImage` carries a picture produced despite damage.
