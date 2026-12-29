## Unreleased: the fast loop in the runtime

- `Runtime::run_module_fast_slice` runs a program's image in the fast loop,
  and otherwise in the stack interpreter. The board lends a `fast::FastForm`
  (cache and frame); the runtime owns the paused cursor, so any run start and
  any release end it. Behind the `fast-form` feature; no board enables it.
- Untimed slices only; timed slices are BVM25 step 5.3.
