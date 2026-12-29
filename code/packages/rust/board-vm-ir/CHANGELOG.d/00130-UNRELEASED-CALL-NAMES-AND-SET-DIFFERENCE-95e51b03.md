## Unreleased — call names and set difference

- `CALL_FEATURES` rows are now `CallFeature { id, name, feature }`, the name
  taken from the constant's identifier, for the export to other languages.
- `FeatureSet::difference`, the bits one set has that another lacks, for
  diagnostics.
