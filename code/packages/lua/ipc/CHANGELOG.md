# Changelog — ipc (Lua)

## Unreleased

- Port `tests/test_ipc.lua` off `busted` onto `coding_adventures.test_bootstrap` (`Harness.Suite`, `Expect.expect`, `Harness.run_main` emitting TAP v14), and update `BUILD` / `BUILD_windows` with `# build-tool: deps=lua/test_bootstrap`.

## 0.1.0 — 2026-03-31

### Added
- `Pipe` — circular buffer byte stream with read/write ends, EOF and broken-pipe detection
- `MessageQueue` — FIFO of typed messages with capacity limits and type-filtered receive
- `SharedMemory` — named byte region with attach/detach and bounds-checked read/write
- `Manager` — kernel IPC coordinator managing all pipe, queue, and shm resources
- Immutable (functional-style) API throughout
- 95%+ test coverage via busted test suite
