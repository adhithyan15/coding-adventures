## Unreleased — inject the collector and platform constants into the array driver

### Changed

- `array_driver.main()` takes optional `collect_fn` and `host` keyword arguments; the defaults are the real collector and `sys`.
- Tests pass fakes instead of using `mock.patch.object`; the "never probe the host" rule is now a source check (CI-S16, #22857).
- The host constants have a `HostConstants` protocol, and the source check covers every module on the run path, with a negative control.

