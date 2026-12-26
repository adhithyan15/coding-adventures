## Unreleased — inject the listener, loop, server and signal installer into main

### Changed

- `main()` takes `listener_factory`, `loop_factory`, `server_factory` and `install_signal` keyword arguments whose defaults are the real ones.
- The `main()` tests pass fakes instead of patching module names, no longer install real signal handlers, and now cover the shutdown signals and a failed listen (CI-S16, #22857).

