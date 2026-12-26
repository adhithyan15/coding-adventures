- Report Elixir's honest `not_enforceable` secret-erasure capability rather than
  echoing the manifest's Rust-authored `guaranteed`. Immutable, garbage-collected
  BEAM values cannot promise physical overwrite.
