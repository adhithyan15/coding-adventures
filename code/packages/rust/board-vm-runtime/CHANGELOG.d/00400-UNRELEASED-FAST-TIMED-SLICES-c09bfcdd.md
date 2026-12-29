## Unreleased: timed slices in the fast loop

- `Runtime::run_module_fast_timed_slice`: wall limit, owed sleeps (the last
  instruction's too) and the stopped-clock test, shared with the stack
  interpreter and compared with it slice by slice.
- The fast loop, its charge table and the translator's charge rule are under
  their own source hash beside `DISPATCH_FORM`.
