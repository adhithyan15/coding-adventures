- Stop returning `requested_by` from `smart_home.pair_bridge` and
  `smart_home.complete_pairing`. It is typed `AgentId`, and sessions are also
  created by the HTTP and pairing services under other principals, so a model
  completing a session it did not start received that principal's identity. The
  field stays on the supervisor-facing `list_pairing_sessions`.

