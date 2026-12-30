- `invoke_for_agent` now refuses the fifteen peer-naming smart-home tools
  before their handlers run, inheriting the input-side S-I7 check added to
  `InMemoryToolRuntime::register_handler`. It returns
  `ToolApiError::ToolNamesAnotherAgent` rather than a failed `ToolResult`.
