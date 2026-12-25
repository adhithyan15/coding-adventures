- Add `record_undispatched_command_tool` for callers with no integration: it
  authorizes, publishes a `NotDispatched` result and leaves the state cache
  alone. `RuntimeCommandResultSummary` gains `not_dispatched_results`.
  Integrations keep using `execute_command_tool` unchanged (#22156).
