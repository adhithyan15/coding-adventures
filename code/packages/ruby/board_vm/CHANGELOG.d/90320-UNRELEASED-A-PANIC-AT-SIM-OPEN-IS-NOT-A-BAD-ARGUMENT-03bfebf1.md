## Unreleased: a panic at sim open is not a bad argument

- `SimTransport` no longer turns a native panic at open into `ArgumentError`, which
  reads as a bad endpoint: it stays the `RuntimeError` it was raised as.
