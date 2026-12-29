- The five native fuzz passes in `BUILD` and `BUILD_windows` are now bounded
  by execution count (`-fuzztime=Nx`) instead of a 5 s clock. When a
  time-bounded fuzz run's deadline expired in the middle of an execution,
  Go's coordinator could report `context deadline exceeded` as a test failure,
  even though no input failed. This failed `FuzzCheckedEdgeMutationClasses`
  on macOS after 115,837 executions (#22497). Each count is at least the
  work one 5 s pass did on CI. The three fast targets use 120,000; macOS
  reported 114k to 117k. `FuzzConcurrentGraphModelHistories` uses 10,000;
  macOS reported 6,554. `FuzzEdgeIdentityModel` uses 30,000: macOS reported
  only 1,001, but the coordinator counts a worker's executions only when a
  batch finishes, so a timed run under-reports this target. Its measured
  throughput is about 30,000 executions in 5 s. The fuzz budget is unchanged
  or larger, and no deadline remains for it to lose to.

