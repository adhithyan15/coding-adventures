---
category: Testing & coverage
---

# A test that a relative path is refused proves nothing unless the path reaches a file

The build tools refuse to search relative `PATH` entries for git. The Rust
test asked for `.` and `opt` and expected no git, but the test's working
directory held neither, so it passed with the absolute-entry filter removed
(#22382). Elsewhere a second layer (the symlink walk, the identity check)
refused the same input, so removing one layer failed no test.

### What to do

- Plant a file the relative entry really reaches, and assert that it does.
- For layered refusals, remove each layer in turn and require a failing test.
  Where another layer refuses the same real input, give the layer a seam (pass
  the question in as a function) and test it with a fake that says "inside"
  for exactly one path.
