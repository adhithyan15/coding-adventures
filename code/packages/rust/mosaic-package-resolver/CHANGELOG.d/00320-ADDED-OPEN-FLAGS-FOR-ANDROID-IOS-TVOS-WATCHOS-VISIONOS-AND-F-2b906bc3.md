### Added — open flags for Android, iOS, tvOS, watchOS, visionOS and four more Linux architectures

A FIFO swapped in after a file's check could block the open for ever on
these targets, which opened with no flags:

- Android (x86_64, x86, aarch64, arm, riscv64), iOS, tvOS, watchOS,
  visionOS, and Linux on powerpc, powerpc64, s390x and loongarch64 now pass
  `O_NOFOLLOW | O_NONBLOCK | O_NOCTTY`.
- The values are one table in `src/lib.rs`, which also generates the `cfg`
  arms, each value with the line it was read from.
- A test pins every target's numbers on any host, with a negative control
  (a corrupted or missing row is reported). Only the host's own numbers are
  tried against a kernel; the new targets were not compiled or run, their
  standard libraries not being installed.
- UI34 §5.1.1 describes the open-flag table, and no longer says the FIFO
  race is open.
