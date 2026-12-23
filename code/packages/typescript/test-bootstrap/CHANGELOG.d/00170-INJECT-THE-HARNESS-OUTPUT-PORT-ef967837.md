### Inject the harness output port

- **Behaviour change:** `Suite.run` no longer writes to the console. Pass a `report` (`HostReport`: `info`, `problem`) or read `Summary.tapOutput`; the CLI passes one, and its TAP is byte-identical.
- New `src/host-ports.ts`, and `tests/host-free.test.ts`, which keeps `src/` free of `console`, `process`, `fs` and `child_process`.
