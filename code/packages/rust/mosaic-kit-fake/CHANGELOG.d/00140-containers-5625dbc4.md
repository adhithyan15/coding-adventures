## Containers in the recording kit (UI97 brick 5)

- The kit records, mounts and drives `Column`, `Row` and `Group`; the input and
  agent drivers take them as vector fixtures.
- `items()` is now the top-level nodes, and `buttons()` is in reading order.
- A container fixture nested past `NODE_MAX_LEVELS` is refused as a failure
  before the driver goes further down, so a hand-built one cannot overflow
  the stack.
