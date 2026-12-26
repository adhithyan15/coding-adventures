- `serve_process`: the binary's whole serve loop, as a library function, so
  a test binary can run exactly what production runs (P2.6d-2b). `main.rs`
  keeps only the unsafe descriptor adoption.
