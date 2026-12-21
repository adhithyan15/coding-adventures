- `register_all` pre-flights both definitions before registering either,
  matching what `register_into_host` already did at the host boundary. The
  bare-runtime path had been missing it, and it became reachable when
  `InMemoryToolRuntime` gained the S-I7 input refusal: `request_direct` names
  a peer through `consumer_agent_id`, so on an agent surface the old loop
  registered `request_lease`, refused `request_direct`, and left a vault
  holding exactly the half that looks healthy.

