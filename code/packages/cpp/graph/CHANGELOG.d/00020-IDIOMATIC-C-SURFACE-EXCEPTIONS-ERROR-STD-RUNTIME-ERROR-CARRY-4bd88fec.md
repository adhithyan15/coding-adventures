- Idiomatic C++ surface: exceptions (`Error : std::runtime_error` carrying an
  `ErrorKind`) where the Rust crate returns `Result`, `std::optional`-based edge
  cells, and a faithful `total_cmp` (Rust `f64::total_cmp`) for deterministic
  edge ordering. Verified clean under ASan + UBSan.
