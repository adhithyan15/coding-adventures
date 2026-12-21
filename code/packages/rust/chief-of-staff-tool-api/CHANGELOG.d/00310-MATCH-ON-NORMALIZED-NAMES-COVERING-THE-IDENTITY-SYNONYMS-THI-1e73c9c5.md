- Match on normalized names covering the identity synonyms this repo actually
  uses -- `host_id` and `host_name` (the host name IS the agent id),
  `principal_id`, `originator_id`, `recipient` -- and normalize case and
  separators, since `validate_schema_key` permits `agentId` and nothing
  enforces snake_case.

### Security

