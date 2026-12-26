- Report a quarantine's `permanent` and `expired` flags, and its `boot_id`
  alongside `until_ns` when it lifts, so a client cannot mistake *that* reading
  for its own clock. The observation's `started_at_ns`, `last_heartbeat_ns` and
  `last_restart_ns` are still reported bare.
