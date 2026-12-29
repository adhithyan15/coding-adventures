## Unreleased — the build tool knows this package needs board-vm-session

- `BUILD` declares `# build-tool: deps=rust/board-vm-session`. Before, a change
  to the Rust session (or anything it links) did not select this package, so
  its real-session tests did not run (#24265).
