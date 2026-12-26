- Added runtime-authorized desired-state set and clear routes, including a
  Home Assistant-style `POST /api/states/:entity_id` controller surface that
  creates desired targets instead of rewriting observed state.
