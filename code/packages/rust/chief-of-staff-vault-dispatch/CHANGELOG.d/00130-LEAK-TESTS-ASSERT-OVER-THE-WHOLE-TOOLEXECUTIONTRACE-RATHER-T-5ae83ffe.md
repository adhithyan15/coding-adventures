- Leak tests assert over the whole `ToolExecutionTrace` rather than the
  `ToolResult`, because `ToolResult` has no `events` field — a leak test built
  on it would silently skip the one channel the runtime does not validate.
