## Unreleased — A serial transport that works on real boards, and programs written in Ruby

- **Changed:** `SerialTransport` is now the Rust link of `board-vm-session` (start-up synchronisation, console-text filter, per-exchange deadline, quiet close; BVM04h 2.3). The `stty` plus `File.open` transport it replaces had never been run on a board. New keywords: `console_prefix:`, `settle_ms:`, `pseudo_terminal:`, `link:` (injected), and `ping`. `Connection` takes `console_prefix:` and `settle_ms:`. A failed exchange closes the port and raises `TransportError` (a garbled reply was a `ProtocolError` before).
- **Added:** `Program.build`, a block DSL that writes assembly words which Rust assembles, and `Workloads.mix`, `toggle`, `pulse`, byte-identical to the BVM20 bench host's.
- **Added:** `experiments/` — `check_workloads.rb`, `run_workloads.rb`, `iterate.rb`.
- Tests: a fake board behind a pseudo-terminal injects a dirty line, a stale answer, a console flood, silence, a garbled frame and an unplugged cable into the real native link.
