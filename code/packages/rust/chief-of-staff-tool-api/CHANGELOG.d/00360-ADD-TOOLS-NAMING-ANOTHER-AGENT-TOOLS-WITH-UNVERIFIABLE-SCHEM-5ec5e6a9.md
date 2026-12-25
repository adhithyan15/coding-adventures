- Add `tools_naming_another_agent`, `tools_with_unverifiable_schema` and
  `v1_agent_tool_catalog`, making D18S S-I7 checkable: in V1 an agent's view
  contains no agent identity and the agent cannot supply one. These are
  conformance checks, not a runtime gate -- the enforcement points that decide
  a real agent's surface are the signed manifest and host registration, and
  wiring them is tracked separately. The check walks nested objects and arrays, because a peer
  identity in `delivery.recipients[].agent_id` authorizes as much as one at the
  top level and is easier to miss in review.
