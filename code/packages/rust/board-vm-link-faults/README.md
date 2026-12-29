# board-vm-link-faults

A fake wire for Board VM transport tests. It is a dev-dependency only: no
production crate links it.

Every Board VM transport sits on something that moves bytes (a TCP socket, a
serial port, a UART, a USB CDC endpoint). Real ones fail in ways that are hard
to produce on demand, so this crate scripts them:

| Piece | What it does |
|-------|--------------|
| `Step` | one thing a read can do: deliver bytes, report end of file, return an I/O error kind, or repeat a byte forever (a stuck line) |
| `WriteStep` | one thing a write can do: accept up to `n` bytes, accept none, or fail |
| `FaultyStream` | `Read + Write` over those scripts, with an optional peer that answers each complete frame |
| `mutate` | drop, duplicate, swap, flip and truncate bytes |
| `SeededRng` | a replayable generator (SplitMix64 from `test-bootstrap`) |

A script that runs out reports `TimedOut`, the way an idle port does, so a
test that expects too many bytes fails instead of hanging.

```rust
use board_vm_link_faults::{FaultyStream, Step};
use std::io::{ErrorKind, Read};

let mut stream = FaultyStream::new();
stream.push(Step::Data(vec![1, 2]));
stream.push(Step::Error(ErrorKind::ConnectionReset));

let mut byte = [0u8; 1];
assert_eq!(stream.read(&mut byte).unwrap(), 1);
assert_eq!(stream.read(&mut byte).unwrap(), 1);
assert_eq!(stream.read(&mut byte).unwrap_err().kind(), ErrorKind::ConnectionReset);
```

## Where it is used

`board-vm-stream`, `board-vm-tcp`, `board-vm-serial`, `board-vm-uart`,
`board-vm-usb-cdc`, `board-vm-uno-r4-uart`, `board-vm-uno-r4-usb-cdc`,
`board-vm-fixed-stream`, `board-vm-client` and `board-vm-loopback`. It is one
crate, not a copy in each, so that "a short read" means the same thing in all of
them.
