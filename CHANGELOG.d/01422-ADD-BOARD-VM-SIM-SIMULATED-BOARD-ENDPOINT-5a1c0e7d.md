### Add a simulated board endpoint to the Board VM CLI

- `board-vm sim` (and `--endpoint sim://` on `repl`, `smoke`, `bootloader-reboot`)
  runs the Board VM REPL against the in-process loopback board, printing pin
  changes as `[sim] D13 HIGH`, so the blink loop works with no hardware.
- The loopback board moved from a CLI dev-dependency to a dependency; the REPL
  now reports mistyped commands and keeps going. Spec: BVM04 "Simulated Board
  Endpoint". Adds an end-to-end CLI session test that runs in CI.
