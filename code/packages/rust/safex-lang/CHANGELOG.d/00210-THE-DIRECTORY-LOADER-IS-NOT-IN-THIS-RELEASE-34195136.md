## The directory loader is not in this release

- Removed the `safex-module-dir` crate, the directory loader of SAFEX23 §7.3,
  and with it SafeX's direct `rustix` dependency. SafeX compiles from strings
  and touches no file system: a host supplies module bytes through the injected
  `ModuleLoader`, for example `MemoryLoader`.
- The repository owner decided not to ship a file-system loader for now. A
  directory loader is to return on the forthcoming host file-system interface
  spec, a cross-platform interface that is still to be written.
- The removed loader's work, including its hard-link race fix, is preserved on
  the branch `fix/safex-module-dir-hardlink`. SAFEX23 §7.3 keeps the security
  requirements a future directory loader must meet.
