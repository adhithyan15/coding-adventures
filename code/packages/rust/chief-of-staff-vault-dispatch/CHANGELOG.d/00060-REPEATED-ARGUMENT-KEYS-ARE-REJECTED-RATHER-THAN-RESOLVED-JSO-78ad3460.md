- Repeated argument keys are rejected rather than resolved. `JsonValue::Object`
  preserves duplicates and the schema validator checks every occurrence, so
  nothing type-invalid slips past — but the schema constrains types, not values.
  Since D18D V4 puts per-call authorization in the policy engine, a policy
  parsing arguments with map or last-wins semantics would authorize one name
  while the handler fetched another, both components individually correct.
  Rejecting removes the category rather than betting on two parsers agreeing.
