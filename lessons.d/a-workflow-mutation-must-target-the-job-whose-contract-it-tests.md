---
category: CI & GitHub Actions
---

# A workflow mutation must target the job whose contract it tests

When D199 added a native Go resolver job after `jobs.build`, three OCaml
bootstrap attack fixtures still used `rfind` on the complete workflow text.
The changed checkout literal belonged to the later Go job, so the OCaml
validator saw the original `jobs.build` value and correctly accepted it. The
59-test metadata job then failed because those mutations had not exercised the
OCaml boundary. Other attack cases deliberately target
`ocaml-capability-gate`, so moving every mutation to `jobs.build` would erase
real coverage.

Scope each identity mutation to the exact owning job and step: bootstrap
attacks use `jobs.build`, capability-setup attacks use
`jobs.ocaml-capability-gate`. Assert that the intended node changed, unrelated
jobs stayed byte identical, and the validator rejected the changed workflow.
Keep an unrelated later duplicate literal in a regression so adding a new job
cannot redirect the mutation silently.
