### Changed — the resolver sets its open flags itself, with no `libc` dependency

`libc` was added by the change above for four open-flag constants. The
repository takes no new third-party dependency, so it is gone:

- `O_NOFOLLOW`, `O_NONBLOCK` and `O_NOCTTY` are private constants, chosen
  by target operating system and architecture, each read from that
  platform's header: Linux on x86_64, x86, aarch64, arm and riscv64, and
  macOS on x86_64 and aarch64. A unit test proves `O_NOFOLLOW` (`ELOOP`)
  and `O_NONBLOCK` (a FIFO open returns) on the machine running it.
- `O_CLOEXEC` is no longer passed: std sets it on every file it opens, and
  a Linux test checks that.
- **Narrower than before:** every other target (Android, iOS, the BSDs and
  other Linux architectures among them) now opens with no flags. There a
  FIFO swapped in after the check blocks the open for ever. A link swapped
  in is still refused on Unix by the device and inode check.
