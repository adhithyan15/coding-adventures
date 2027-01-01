## Unreleased - session protocol

- New crate and binary `board-vm-session` (spec BVM04h): one request per line on stdin, one response line per request on stdout, for hosts that can start a program but cannot use a C interface.
- Requests `hello`, `caps`, `upload` (hex or assembly words), `run`, `stop`, `ping`, `reset`, `quit` over serial, TCP, Bluetooth and `sim://`.
- Fixed limits on line length, module size, assembly words, program id, budget and listed simulator events.
- A transport or protocol error drops the connection; the next request reconnects and says HELLO first.
