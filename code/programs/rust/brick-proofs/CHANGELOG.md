# Changelog: `brick-proofs`

## 0.1.0

- New program (ING05 K3, #21571): `conform`, `conform --chip`, `index`, `gen`, `check`.
- Worked brick `ripple-adder` (`width=4` real, `width=2` twin) with contract, receipt and lock.
- Independence checks (source scan, manifest edges, model file list), the generated indexes and
  their `merge=union` attribute, hostile-input tests for every reader.
- Five planted-defect tests, each with its own named reason.
