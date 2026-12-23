- Exclude `vault.request_direct` from the V1 agent surface: it requires a
  `consumer_agent_id`, naming a peer the agent cannot know exists.
  `vault.request_lease` is unaffected. The tool stays correct on the
  supervisor-side path, where the consumer comes from wiring.
