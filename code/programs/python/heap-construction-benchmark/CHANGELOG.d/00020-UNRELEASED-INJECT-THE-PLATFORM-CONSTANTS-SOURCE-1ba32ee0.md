## Unreleased — inject the platform constants source

### Changed

- `driver.run()` takes an optional `host` (default: `sys`) for the OS and architecture strings.
- Tests pass fakes instead of patching `driver.sys` and `platform`; the "never probe the host" rule is now a source check (CI-S16, #22857).
- The host constants have a `HostConstants` protocol, and the source check covers every module on the run path, with a negative control.

