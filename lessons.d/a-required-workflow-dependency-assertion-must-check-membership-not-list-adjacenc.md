---
category: CI & GitHub Actions
---

# A required workflow dependency assertion must check membership, not list adjacency

S14 added `consumer-validation` to the required `ci-gate` dependencies. The
OCaml capability-gate workflow test asserted that `contracts` and
`ocaml-capability-gate` were adjacent in the YAML list, so the metadata job
failed even though the OCaml gate was still required.

Extract the dependency list from the specific gate job and assert membership
for each required job. Keep a regression case with an extra dependency in a
different order, and one that removes only the required dependency; the first
must pass and the second must fail.
