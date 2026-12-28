### [Unreleased] KILN22 slice 4b: evidence floors and error codes

- A marker may raise the evidence floors (`evidence_floors`); the run hands
  them to the judge.
- Pilot gate (CWE-693): `evidence-floor-lowered` refuses a floor that head
  lowers or drops, and `contract-error-removed` an error code taken out of a
  package's contract.
- Pilot gate (CWE-693): `evidence-removed` refuses dropping the `property` or
  `fuzz` action or a fuzz target, `contract-undeclared` dropping the contract
  from `unit` or `property`, and a marker with floors cannot be removed. An
  action in `removed_actions` now still lists its tests in `removed_tests`.
- Pilot gate (CWE-693): fewer `property` tests than base is `evidence-removed`,
  and removing the marker of a package with a `property` or `fuzz` action is
  `evidence-marker-removed`.
