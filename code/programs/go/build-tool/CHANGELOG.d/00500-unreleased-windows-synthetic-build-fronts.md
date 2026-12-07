### Fixed

- Initialize the synthetic Rust IR Windows build front as an executable recipe
  with the same Warrant provider edge as the shared front. Pin the Windows
  selector and graph edge so platform-specific plan tests do not execute an
  input-hash placeholder.
