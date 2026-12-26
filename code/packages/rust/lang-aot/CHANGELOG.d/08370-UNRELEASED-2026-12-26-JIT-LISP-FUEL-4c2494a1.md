## Unreleased - 2026-12-26 (jit_lisp asks for its fuel cap, #22950)

* `run_mccarthy_on_jit` sets its step cap with `with_step_cap`, because
  `GenericCirJit` no longer applies one by default. Its bound is unchanged.
