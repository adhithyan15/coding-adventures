## Unreleased - 2026-12-26 - typed step budget

`WasmExecutionEngine::set_step_budget(StepBudget::Limited(n))` bounds the
instructions each top-level call dispatches (LANG110 SM18). Exhaustion is a
`TrapError` with `limit: Some(Limit::StepBudget { budget: n })`, which no
`try_table` clause can catch. The default is unlimited.

`TrapError` gains the public field `limit`; code that builds one with a struct
literal must set it. The README now lists the crate's `unsafe` code and host
APIs.

A `TrapError` that carries a `limit` never crosses a call boundary as an
exception, even if a host function also set `is_exception`.
