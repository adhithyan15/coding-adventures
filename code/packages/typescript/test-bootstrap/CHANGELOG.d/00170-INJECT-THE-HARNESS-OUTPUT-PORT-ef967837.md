### Inject the harness output port

- **Behaviour change:** `Suite.run` no longer writes to the console. Pass `tap` (and `report` for diagnostics) or read `Summary.tapOutput`; the CLI passes both, and its TAP is byte-identical.
- New `src/host-ports.ts`, and `tests/host-free.test.ts`, which keeps `src/` free of `console`, `process`, `fs` and `child_process`.
