- `write_test_secret(path, bytes)`, behind a new `test-support` feature:
  the crate's own test writer (Unix mode 0600; Windows: the user as owner
  and a protected DACL with only the user's ACE), for other crates' tests
  that feed secrets to a loader built on this one. The CLI's vault tests
  needed it on windows-2025, where no portable `std` call sets that DACL.
  Production builds never enable the feature.
