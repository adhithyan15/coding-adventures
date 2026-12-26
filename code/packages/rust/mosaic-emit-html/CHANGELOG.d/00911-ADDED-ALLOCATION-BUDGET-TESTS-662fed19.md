- **Tested: typical and refused inputs stay under allocation budgets.**
  - `tests/alloc_budget.rs` installs `test-bootstrap`'s counting allocator
    and asserts that typical work stays under a stated number of allocated
    bytes, and that a refused input costs little. The harness is an in-repo
    dev-dependency; no third-party code is added.
