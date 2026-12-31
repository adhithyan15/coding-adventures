- Unreleased — connection policy
  - Added:
    - `ConnectionPolicy` (off by default): a cap per peer IP, a request deadline
      from accept (defeats a byte-at-a-time client), a write deadline (a reader
      that takes nothing), and replies to send on each refusal.
    - `StreamConnectionInfo::local_addr`: the address the peer connected to.
  - Fixed:
    - A failed `accept` (peer already gone, out of descriptors) ended `serve()`.
      It now pauses briefly and keeps serving. A connection that cannot be
      registered is closed instead of failing the server.
