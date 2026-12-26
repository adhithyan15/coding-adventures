### Fixed

- The effect certificate did not list `TableMachine`'s public functions, which
  lived outside `src/lib.rs`, the only file the certificate reads for entry
  points. They now live there.
