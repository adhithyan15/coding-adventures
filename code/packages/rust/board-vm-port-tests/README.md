# board-vm-port-tests

Test-only crate. It drives each Board VM port's real device and stream
endpoint on the host, through the public client, with only the wire and the
pins faked.

It currently characterises two defects. The tests assert **today's** behaviour,
so they fail when a fix lands and must be updated with it.

| Test file | Issue | What it pins down |
|---|---|---|
| `tests/upload_size_limits.rs` | #24181 | the largest module each port can receive |
| `tests/stop_running_program.rs` | #24182 | what a budget, a STOP and a background run do on each firmware loop |

It is not a member of the client's dependency closure, which the client's
verification profile pins.

## Running

```sh
cargo test --locked -p board-vm-port-tests
```

The TCP tests bind a localhost socket. The Uno R4 SerialUSB, UART and bench
loops cannot be linked on a host (their `main` is ARM only, or C), so their
bodies are reproduced in the tests.
