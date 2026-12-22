- **A failed tool execution no longer kills the host** (level-one-host spec;
  #22146). `Failed` from `ExecuteTool` other than `Unavailable` becomes an
  `is_error` result `{ kind: "tool_failed", details: { reason } }` that the
  model sees, and the tool loop continues under the existing eight-turn
  bound. Previously the host exited with the input unacknowledged, so a
  supervised restart replayed it into the same failure. Still fatal:
  `Unavailable` during tool execution, a wrong response shape or mismatched
  call, authenticated-control failures (including termination), and the
  exhausted tool-turn budget.

