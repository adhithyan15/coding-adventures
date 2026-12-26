## Unreleased — inject the host into logname, nproc, tty and whoami

### Changed

- `main()` takes an optional `argv` and the host query it needs (`getlogin`, a CPU `host`, `ttyname`, `getuser`). The defaults are the real host, so the command line behaves as before.
- Their tests pass fakes instead of patching `os`, `getpass` or `sys.argv` (CI-S16, #22857). The macOS fallback in `nproc` is now tested on every platform, not skipped on Linux.
- The CPU host is typed by the `CpuHost` protocols; all injected queries default on `None`.

