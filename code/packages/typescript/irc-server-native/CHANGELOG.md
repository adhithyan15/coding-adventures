# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed (test runner)

- Tests run on Node's own runner through `@coding-adventures/test-bootstrap` (spec B06b); `vitest` and `@vitest/coverage-v8` are gone. The native build is unchanged.
- `BUILD` now fails below 95% line or branch coverage of `src/index.ts`, or if that file is missing from the coverage report.
- `IrcServer` takes an optional second argument, `load`, that returns the native engine; it defaults to the compiled addon. It lets the constructor defaults be tested against a fake. This is a hand-written bridge, recorded as a generation gap in `required_capabilities.json`.
- Added tests for the constructor options and defaults.

### Changed

- `BUILD_windows` now builds the N-API addon and runs the tests on Windows (same steps as the Unix `BUILD`) instead of skipping. The N-API symbols are imported from `node.exe` through `node-bridge`'s `raw-dylib` table, so no `node.lib` is needed; the stale `build.rs` comment saying otherwise is corrected.

## [0.1.0] - 2026-06-14

### Added

- `IrcServer` — a TypeScript facade for a high-performance IRC server whose IRC
  and TCP logic run entirely in Rust (`irc-net-reactor` on the home-grown
  kqueue/epoll reactor). Control surface: `serve` (non-blocking; the loop runs on
  a background thread), `stop`, `dispose`, `running`, `localHost` / `localPort` /
  `localAddr`.
- `irc_native_node` N-API addon (Rust cdylib via the zero-dependency
  `node-bridge`): a `newServer(...)` factory returning an object with `serve` /
  `stop` / `running` / `localHost` / `localPort` / `dispose`. No per-message
  callback into JavaScript, so no threadsafe-function machinery — the blocking
  `serve()` runs on a `std::thread::spawn`ed background thread.
- `build.rs` (macOS `-undefined dynamic_lookup`), `BUILD` (cargo build → copy
  `.node` → `npm ci` → `tsc` → `vitest`), `BUILD_windows` skip (Node import lib),
  `tsconfig` / `tsconfig.test` / `vitest.config`, and an ESM loader via
  `createRequire`.
- End-to-end tests (vitest, real `net` sockets): ephemeral-address reporting,
  `running` flips after `serve`, registration + PING/PONG, channel `PRIVMSG`
  broadcast between two clients, and the dispose-while-running guard.

### Security / robustness

- `serve()` runs on an **owned clone** of the engine, so a concurrent `dispose()`
  cannot cause a use-after-free (mirrors the Python and Ruby bindings). The
  `NativeServer` `Drop` stops and joins the background thread on GC so a server
  is never leaked.
