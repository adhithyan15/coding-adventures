## Added — allocation budget tests with the in-repo counting allocator

- `tests/alloc_budget.rs` installs `test-bootstrap`'s counting allocator and
  asserts that typical work stays under a stated number of allocated bytes,
  and that cost grows linearly with the input. The harness is an in-repo
  dev-dependency; no third-party code is added.
