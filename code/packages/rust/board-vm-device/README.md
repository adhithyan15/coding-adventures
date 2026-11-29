# board-vm-device

Generic board-side protocol device core for Board VM firmware.

The crate turns validated raw protocol frames into runtime operations over a
caller-provided `BoardHal`. It owns the in-RAM uploaded program, upload CRC
checks, capability reporting, run/stop responses, and structured board error
frames.

Board targets such as Uno R4 supply the concrete HAL and descriptor. They can
either feed decoded raw frames into `BoardVmDevice` directly or wrap a UART, USB
CDC, BLE, TCP tunnel, or simulator byte stream with `DeviceStreamEndpoint`. The
stream endpoint reads one zero-terminated COBS wire frame, dispatches it through
the device, writes the encoded response frame, and keeps the transport itself
board-specific. Blocking transports can use `serve_one()`, while USB CDC-style
transports can use `serve_available()` to return quickly when no host byte is
ready.

Background `RUN` requests are scheduled into a resumable VM cursor and execute a
bounded instruction slice before returning `RUN_REPORT`. Firmware can call
`poll_background()` between transport events to continue the active program
without making the protocol server disappear behind a long-running bytecode loop.

`STOP`, `RESET_VM`, program replacement, reboot, and reset-before-run propagate
runtime cleanup failures as error responses. A failed reset does not report
`STOPPED`, start another run, or request reboot; background work is cleared and
the runtime can retry the retained HAL resources on a later reset.
