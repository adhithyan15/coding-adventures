## Unreleased — the UDP read length is a fault of its row

- `network.udp.read_bytes` lists `LengthAboveBuffer => 1`: the runtime now
  refuses a length above 32 before the handle is popped.
