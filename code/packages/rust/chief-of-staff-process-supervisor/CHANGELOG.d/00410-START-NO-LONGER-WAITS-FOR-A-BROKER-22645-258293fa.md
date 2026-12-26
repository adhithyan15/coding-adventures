- `start` no longer waits for the host's broker to become ready (#22645). A
  slow or silent broker stalled every daemon API request and tick for up to
  its ready timeout. The relay thread now checks `Ready`, the host is offered
  its secure channel only after that, and the broker's deadline is capped by
  the host's. A missed deadline, wrong `Ready` or early exit is reported by a
  later `inspect` as `BrokerLaunch`, a launch failure, instead of by `start`.
  A `stop` before the handshake is no longer reported by `launch_failed` as a
  launch failure.
