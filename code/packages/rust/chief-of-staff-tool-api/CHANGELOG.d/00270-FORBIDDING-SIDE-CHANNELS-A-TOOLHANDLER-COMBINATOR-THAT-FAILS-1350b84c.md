- `forbidding_side_channels`, a `ToolHandler` combinator that fails any call
  whose handler populated `artifact_refs`, `memory_refs`, or `events`. The
  runtime cannot know which tools must leave those empty; this is how a binding
  says so once, at registration, and has it checked on every call.
