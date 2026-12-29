---
category: Testing & coverage
---

# A lazily opened port needs an owner that closes it, and a test for what runs next

Making Python's `connect` open its serial port from `port=` gave `Connection` a
resource with no `close`. `flash` then ran the upload tool while the process
still held the port, and after a Pico upload the cached transport named the old
path. The tests only asked whether a call reached the board.

When an object starts building a resource for itself, give it `close` in the
same change, record whether it built it (never close an injected one), and test
what needs the resource released: a flash, a port change, a second close.
