- Unreleased — accept backoff and write deadline
  - Fixed:
    - A lasting `accept` failure was retried every 10 ms for ever. The pause now
      doubles up to 1 s with the listener unwatched, and `serve` returns the error
      for a closed or invalid listener, or after 64 failures with no connection.
    - A `request_deadline` without a `write_deadline` let a client that never read
      keep its connection; the request deadline now bounds output too.
    - Documented that the per-peer cap counts one exact IP (an IPv6 /64 passes it).
