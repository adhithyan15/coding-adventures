## Unreleased - 2026-12-26 - WasmRuntime::with_step_budget

`WasmRuntime::with_step_budget` applies a step budget to every call made
through the runtime, start functions included, and re-exports `StepBudget` and
`Limit` (LANG110 SM18). The default is unlimited. The README now lists the
crate's ambient host API use.
