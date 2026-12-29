- Route both platform BUILD fronts through the test-only runner, which reads
  the current Git commit, rejects a mismatched caller revision, and fails if
  test discovery selects zero tests. Dirty working bytes remain separate from
  the commit label and local source hashes.

