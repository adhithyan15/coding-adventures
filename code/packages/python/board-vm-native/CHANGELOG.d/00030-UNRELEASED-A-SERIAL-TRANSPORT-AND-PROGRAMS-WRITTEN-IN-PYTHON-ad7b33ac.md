## Unreleased — A serial transport, and programs written in Python

- `SerialTransport`: a board on a serial port for `Session`, over the Rust link of `board-vm-session` (start-up synchronisation, console-text filter, per-exchange deadline, quiet close; BVM04h 2.3), with `ping`. The link is injected. A failed exchange closes the port and raises `SerialTransportError`.
- `Program`, a builder that uses `with p.repeat(..)` and operators and writes assembly words that Rust assembles; `workloads.mix`, `toggle`, `pulse`, byte-identical to the BVM20 bench host's.
- `experiments/`: `check_workloads.py`, `run_workloads.py`, `iterate.py`.
- Tests: a fake board behind a pseudo-terminal injects a dirty line, a stale answer, a console flood, silence, a garbled frame and an unplugged cable into the real native link (Unix only).
