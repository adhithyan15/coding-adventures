---
category: Testing & coverage
---

# A shared contract part must not call check-only configuration models

`gen-doc` embeds `contract.part` into implementation documents without the
configuration preamble used by `check-contract`'s model evaluator. A helper in
the shared part that calls generated `cfg_B()` can pass the contract check and
then fail when an implementation document is assembled. Keep fixed-shape
helpers self-contained in `contract.part`; put config-dependent lemmas in
`lemmas.part`, where the evaluator adds the generated config model.
