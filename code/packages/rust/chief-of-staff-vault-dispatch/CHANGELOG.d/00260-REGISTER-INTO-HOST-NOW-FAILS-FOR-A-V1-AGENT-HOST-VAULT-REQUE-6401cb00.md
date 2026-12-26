- `register_into_host` now fails for a V1 agent host: `vault.request_direct`
  requires a caller-supplied `consumer_agent_id`, and D18S S-I7 refuses a tool
  that lets an agent name a peer. Tier and capabilities are still satisfied --
  the refusal is about what the tool lets the caller say, not about privilege.
