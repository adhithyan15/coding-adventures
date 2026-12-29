## Unreleased: no panic payload is dropped in a net

- The NIF nets forget a panic's payload, whose own `Drop` could panic.
- The Linux link flag the NIF's unit tests need is given to `panic-probe`
  builds only, so the release library is linked without it.
