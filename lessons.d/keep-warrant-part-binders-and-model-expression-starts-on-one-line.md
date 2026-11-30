---
category: Rust
---

# Keep Warrant part binders and model expression starts on one line

**What went wrong.** While adding the VOS12 contract tier files, `vos-link check-contract code/packages/rust/vos-thread-contract --root .` rejected `obligations-canonical.part` and `obligations-safety.part` with GD04 `W0001: unexpected token in source`. The tier loader admits each `.part` as a claim-only Warrant block through `claims_of_block`; its layout parser does not accept a `forall` binder header split across physical lines. In the common model, a declaration such as `model init_m(...) -> Thread =` followed by its expression on the next line was also rejected: the expression must start on the `=` line.

**What fixed it.** Put the complete `forall ... .` binder header on one physical line in each obligation and model claim file. Start every model expression on the same line as `=`, for example `model init_m(cfg: Config) -> Thread = Thread(...)`; the expression may continue after an opening delimiter as allowed by the grammar. The declaration-only validation then parsed both tiers, and `check-contract` proceeded to evaluate the model lemmas and mutants.

**What to do next time.** When adding or changing a VOS `.part` file, validate it through the actual `vos-link` loader early. Do not infer that a layout accepted in one generated or evaluator context is accepted by `claims_of_block`; keep part binder headers and model expression starts in the forms admitted by the loader, then run the focused package check again.
