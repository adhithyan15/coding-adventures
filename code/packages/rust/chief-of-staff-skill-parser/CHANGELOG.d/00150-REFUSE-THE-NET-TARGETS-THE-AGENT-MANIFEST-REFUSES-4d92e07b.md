- `parse_skill` refuses `net:dns` and `net:connect` targets that the agent
  manifest refuses, including wildcards, IP literals and a `connect` target
  with no port, as `InvalidCapability`.
