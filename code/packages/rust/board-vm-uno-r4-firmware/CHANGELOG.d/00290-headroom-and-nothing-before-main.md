## [Unreleased] - flash headroom, and nothing before main

- Added: `uno-r4-image-check` fails an image that leaves under 8 KiB of the
  sketch's flash free.
- Tests: no source in the crate may define code that runs before `main`
  (`pre_init`, or a symbol spelled through `export_name` or `global_asm`), and
  installing the artifact CLI's shared stubs is one thread at a time.
