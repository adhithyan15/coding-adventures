- Add bare `host` to the strict vocabulary. Reviewing the declared/undeclared
  split turned up that `names_an_agent` carried `host_id` and `hostname` but
  not `host` -- so a tool declaring `host: String` in an ORDINARY object
  position was unchecked, not just an undescribed one. `host_id` and
  `hostname` are on that list precisely because a host name IS the agent id
  here. No tool in the repo declares a `host` property, and
  `value_key_names_a_peer` still excludes it, so the lenient path is
  unchanged.
