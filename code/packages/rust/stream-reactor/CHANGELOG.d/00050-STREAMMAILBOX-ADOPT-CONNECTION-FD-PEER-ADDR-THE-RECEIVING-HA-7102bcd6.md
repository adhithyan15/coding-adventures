- **`StreamMailbox::adopt_connection(fd, peer_addr)`** — the receiving half of an
  accept fan-out. An acceptor thread accepts on a single listener and round-robins
  each accepted socket to a worker reactor's mailbox; the reactor adopts the `fd`
  via `TransportPlatform::adopt_stream` and then serves it like any connection it
  accepted itself. The enqueue wakes the reactor (PR2 wake handle), so adoption is
  prompt. Admission control (the connection cap) is enforced in the reactor: a
  full reactor drops the `fd` (closing the socket) rather than admitting it; a
  failed adopt drops just that one connection instead of tearing down the reactor.
