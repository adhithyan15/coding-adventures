## Unreleased — synchronisation tests moved to board-vm-serial

- `tests/console.rs` and the synchronisation half of `tests/sync.rs` now live
  in `board-vm-serial`, next to the code. `tests/sync.rs` keeps the tests of a
  session over a faulty serial line and shares the scripted line with them.
