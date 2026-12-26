### [Unreleased] KILN22 slice 4b: evidence minimums

- `Judge` holds each `property` test to 1,000 cases and each `fuzz target ...`
  test to 20,000 iterations and 1,000 accepted inputs, from the
  `kiln-evidence` records they print; `Action.Floors` may raise these.
- The fuzz targets must reach exactly the error codes of the package's Warrant
  file (CWE-693). `ContractErrors` lists them for the gate.
- `EvidenceRemoved` names a dropped `property` or `fuzz` action or fuzz target.
  A code reached with no Warrant file is unknown, and a code is at most 64
  characters (CWE-400).
- `EvidenceRemoved` also names a drop in the number of `property` tests.
