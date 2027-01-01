---
category: Native extensions & FFI
---

# serialport's write timeout on Unix covers only the poll: its descriptor is blocking, so a large write to a stalled device never returns

`serialport` 4.10 opens with `O_NONBLOCK` and then clears it. `write` is
`poll(POLLOUT, timeout)` followed by one blocking `write(2)`, which waits for
the whole buffer once any room is free. A security review found a NIF that
could be held for ever this way. Set `O_NONBLOCK` again on the descriptor
(`open_native`, `as_raw_fd`, `fcntl`), treat `WouldBlock` as "nothing written,
offer it again", and keep the deadline in the caller. Test it on a
pseudo-terminal whose far end never reads, with a watchdog.
