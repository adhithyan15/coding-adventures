- `tests/launched.rs` (P2.6d-3):
  - the launched broker runs with `NoNewPrivs: 1` and `Seccomp: 2`;
  - a key directory, or another secret directory, open to group or others
    refuses the launch before anything is opened;
  - the scratch area is now owner-only, under Cargo's temporary directory.
