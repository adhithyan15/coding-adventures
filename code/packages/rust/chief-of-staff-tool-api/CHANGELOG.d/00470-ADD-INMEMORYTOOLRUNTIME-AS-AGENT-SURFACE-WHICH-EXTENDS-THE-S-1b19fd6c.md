- Add `InMemoryToolRuntime::as_agent_surface`, which extends the S-I7 identity
  walk to tool OUTPUTS. This closes the first clause -- the agent's view
  contains no agent identity -- where the registration gate could not reach it:
  that gate inspects DECLARED schemas, and an `Any` output declares nothing, so
  `context.read_entries` could return `{"entries": [{"agent_id": "peer-7"}]}`
  and pass every check.
