- Normalize the `board-vm-browser` entry in the tracked Rust workspace lockfile
  to Cargo 1.100's dependency ordering. This preserves the dependency graph
  while keeping the RESET source-bound check stable during unlocked workspace
  resolution; the check remains byte-strict and now has a semantic-reorder
  negative control.
