- Added `try_shortest_path` to reject stored negative and nonfinite weights before
  search; legacy `shortest_path` returns an empty path for invalid-weight graphs.
