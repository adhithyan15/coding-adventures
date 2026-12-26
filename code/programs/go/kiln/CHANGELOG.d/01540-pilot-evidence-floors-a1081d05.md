### [Unreleased] KILN22 slice 4b: evidence floors and error codes

- A marker may raise the evidence floors (`evidence_floors`); the run hands
  them to the judge.
- Pilot gate (CWE-693): `evidence-floor-lowered` refuses a floor that head
  lowers or drops, and `contract-error-removed` an error code taken out of a
  package's contract.
