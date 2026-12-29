### Fixed

- Incremental start and finish on Linux x86-64 now consume their trampoline's
  validated pre-prologue register snapshots. Start shades the captured roots;
  finish rescans current caller and global roots before sweeping and abandons
  the cycle on invalid input. The lifecycle and platform fallbacks now live in
  `incremental_scan.rs`; exported ABI names remain available at their prior
  `stack_scan` paths. Native GC and Twig regressions cover both entry routes.
