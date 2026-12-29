## Unreleased — Descriptors at build time

- The device descriptor function is now a `const fn`, so firmware can build its `BoardVmDevice` in a `static` laid out by the image instead of on a boot stack (see `board-vm-device`'s `const fn new`). Behaviour is unchanged.
- This changelog starts here; earlier history is in git.
