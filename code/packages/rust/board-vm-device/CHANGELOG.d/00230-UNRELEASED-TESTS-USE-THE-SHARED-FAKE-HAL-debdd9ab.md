## Unreleased — tests use the shared fake HAL

- Tests only (BVM22a step 3.1a): the fake boards here are now models of the
  shared `FakeHal` in `board-vm-runtime/tests/support/fake_hal.rs`. No
  assertion and no production code changed.
