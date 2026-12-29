## Unreleased: the SerialUSB image builds with Arduino's GCC 7.2.1 (#24253)

- The linked image did not build with the compiler the Arduino Renesas core
  installs: `build.rs` passed a flag GCC 7 does not know, and its forced
  header and `-isystem` order broke `IRQManager.cpp`. Both are gone; the
  sources compile with that compiler's own headers.
- `build.rs` refuses any compiler that does not report 7.2.1.
- The bridge defines `atexit`, which the image needs and no libc supplies.
- Removed: `BOARD_VM_UNO_R4_ARM_COMPAT_ROOT`, `--arm-compat-root`, and the
  artifact helper's pick-up of a compiler from `PATH`.
