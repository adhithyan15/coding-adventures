- Unreleased — a dead adopted connection
  - Fixed:
    - `adopt_connection` returned the error when an adopted stream could not be set
      up (its client had reset it), which ended `serve` on a sharded server. The
      stream is now closed and serving goes on, as after `accept`.
