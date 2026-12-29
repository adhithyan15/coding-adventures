## Unreleased: a panic payload is never dropped

- `enter` and `contain` forget a panic's payload: one whose `Drop` panics
  would have done so outside the net. `panic_text` is now public.
