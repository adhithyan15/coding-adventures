- **Liveness counts requests.** An observation's last heartbeat is now the
  latest of the host's heartbeat and last authenticated frame, and "now" while
  a request is in flight, so a host busy on a slow completion is not stale.
