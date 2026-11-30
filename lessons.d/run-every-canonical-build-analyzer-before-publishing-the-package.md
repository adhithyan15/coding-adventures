---
category: Workspace & package metadata
---

# Run every canonical build analyzer before publishing the package

**What went wrong.** The new `vos-thread-contract` package passed `vos-link check-component`, which verified that its generated BUILD files matched the manifest and that the package row was registered. The first canonical BUILD command that runs the capability analyzer still failed with exit code 2: `manifest validation failed: missing or non-integer version`. The package's `required_capabilities.json` had only `package` and an empty `capabilities` array, omitting the version, schema URI, and justification required by the canonical schema.

**What fixed it.** Use the complete `required_capabilities.json` shape from the existing `vos-sched-contract`: schema URI, integer version 1, the repository package identity, capabilities array, and a truthful justification. Then execute the analyzer command from the package directory and rerun `check-component`.

**What to do next time.** `check-component` validates generated BUILD text; it does not execute each analyzer gate in that text. Before publishing a new package, run every command in its canonical BUILD at least once, including manifest and capability analyzers, rather than treating a successful metadata comparison as command success.
