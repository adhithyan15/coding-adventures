- Drop a carried-forward heartbeat when the live instance reports a later start.
  The pair is rejected at construction, and nothing durable changed on the
  failing tick, so the host was wedged for good.
