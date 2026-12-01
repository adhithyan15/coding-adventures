---
category: Testing & coverage
---

# A Go CLI test helper must restore package-level selection state after each invocation

`run()` parses each test invocation into a fresh `flag.FlagSet`, but
`-plan-closed-language` is copied into package-level state consumed by the plan
emitter. A failure-path test that requested an invalid language left that value
behind; a later direct plan-emitter test then failed according to test order.

CLI test helpers that call `run()` must save and restore package-level state
alongside `os.Args` and `flag.CommandLine`. Direct emitter tests should assert
they start with default state. Keep this cleanup in the test harness when the
production command itself runs once per process.
