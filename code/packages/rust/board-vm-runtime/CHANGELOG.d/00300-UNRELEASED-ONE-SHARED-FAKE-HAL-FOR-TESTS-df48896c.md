## Unreleased — one shared fake HAL for tests

- Tests only (BVM22a step 3.1a). `tests/support/fake_hal.rs` holds the one
  fake, `FakeHal<M: HalModel>`, and `BareHal`; each test file writes a model.
- New test `hal_implementations`: the list of `BoardHal` implementations
  under `code/` must match exactly, and `FakeHal` must write every method.
