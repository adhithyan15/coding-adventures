## Unreleased — fixes from the review of BVM21a N0

- `nonet.sh` accepted a partial network denial (one loopback port allowed).
  It now always applies its own profile, refuses where it cannot, probes
  every proxy address, and the build scripts always go through it.
- `nonet.sh` no longer passes proxy URLs, which can carry a password, as
  arguments to its probe (visible to `ps`); the probe reads its environment.
- `compare_interp.py` refuses a record with a field missing, fewer than 30
  trials per cell (`--not-for-publication` marks every row instead), a second
  boot chunk and an unknown `dispatch_region`; it records raw-file hashes,
  only of a published copy.
- The Pico gates `xip_ctrl` too, and refuses a comparison with no boot record.
- MicroPython builds refuse an edited or untracked checkout and record the
  SHA-256 of each ESP-IDF managed component.
- The Espruino Linux test restarts a process that two Ctrl-C ended (the cause
  of its "upload: Broken pipe", #24239), and `check.sh` now runs it: set
  `BVM_ESPRUINO_LINUX`.
- The same test uploads again when Espruino's Linux build crashes during an
  upload (SIGABRT, a stack overflow in its own `jsiIdle`), a second cause of
  that failure.
- `test_bench_result.c` means the same under a port's floating-point flags.
- `analyze.py` refuses a missing `status`, `dirty_files_at_start` or number
  of trials, and `compare.py` a run that names no commit.
- The Espruino sweep records each upload's attempts and board restarts, shown
  and required by `compare_interp.py`; the Linux test prints crash and restart
  totals and forces a crash in every upload attempt.
- A MicroPython ESP32 build record without `managed_components` is refused.
