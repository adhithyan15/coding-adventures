### Added — the `[contracts]` section (UI95 §7.1)

- `[contracts]` with `warrant = "1"` and `missing = [...]` parses into
  `MosaicPackage::contracts`; absent means the package has not adopted
  component contracts. A wrong `warrant`, a `missing` that is not an array of
  names, or a repeated name is `ManifestError::InvalidContracts`; an unknown
  key is refused by the closed schema like any other.
- Whether `missing` matches the exports is checked by `mosaic-warrant-gate`,
  not here.
