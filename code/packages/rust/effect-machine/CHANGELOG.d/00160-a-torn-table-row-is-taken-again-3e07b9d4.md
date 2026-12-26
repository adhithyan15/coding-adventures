- `TableMachine` moves its state only after every effect function of the row has
  returned, so a torn step leaves the old state and the input given again takes
  the same row (and can cancel again). Changed behaviour: an effect function
  that unwound used to leave the new state behind. Data changes are not undone.
- A torn timer step is now heard before owed reports too.
- `tests/no_test_hooks.rs` also builds the library and checks, from the
  compiler's dependency file, that it reads only `src/lib.rs` and
  `src/capabilities.rs`.
