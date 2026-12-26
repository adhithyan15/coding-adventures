- `MAX_AGENT_LEASE_TTL_MS` (15 minutes) caps the TTL an *agent* may request.
  The lease layer permits 90 days and bounds its table at 4096 rows; together
  those are a squat — fill the shared table at the maximum TTL and every other
  consumer of that manager, trusted host paths included, is locked out for a
  quarter. Capping the agent-facing TTL well under the sweep horizon makes the
  attack self-healing rather than durable.
