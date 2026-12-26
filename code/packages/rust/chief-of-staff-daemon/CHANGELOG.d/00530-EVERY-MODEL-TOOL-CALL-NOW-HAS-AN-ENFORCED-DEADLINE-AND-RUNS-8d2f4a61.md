- **Every model-tool call now has an enforced deadline and runs on a bounded
  worker pool** (D18S P2.6d-4; #22545). A hung handler used to hold its host's
  dispatch worker for ever. The deadline is the tool's `timeout_seconds` (60 s
  if it declares none) and is passed to the handler as `deadline_at`. An
  overrunning call is answered `ToolTimeout` and its result discarded; it is
  not stopped. With all `[data_plane] tool_workers` (default 16) busy, a new
  call is refused with `ToolConflict` and not run. A handler panic is now an
  internal failure for that call rather than the end of the host.
