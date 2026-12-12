### Permit the exact MSVC Rustup sysroot library path

- D174 derives one optional canonical `<sysroot>\lib` path from the existing
  bounded Rust compiler query and admits at most one exact uppercase
  `LD_LIBRARY_PATH` addition for the `x86_64-pc-windows-msvc` host. Derivation
  and ready receipt validation require a fixed drive, canonical spelling,
  directory type, and no-reparse path. Casefold-colliding loader keys, aliases,
  wrong hosts, duplicate copies, and all other additions remain refused.
  Portable mocked-Windows tests cover the new boundary; native Windows CI and
  independent review are still required.
