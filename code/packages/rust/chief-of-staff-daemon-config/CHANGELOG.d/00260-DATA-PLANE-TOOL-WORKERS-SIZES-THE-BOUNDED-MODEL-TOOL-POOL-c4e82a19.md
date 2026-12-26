- `[data_plane]` takes an optional `tool_workers`, the size of the bounded
  pool that model-tool calls run on (D18S P2.6d-4; #22545): 1 to
  `MAX_TOOL_WORKERS` (256), `DEFAULT_TOOL_WORKERS` (16) when absent, read
  through `DataPlaneConfig::tool_workers`.
