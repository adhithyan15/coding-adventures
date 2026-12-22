- A refused delivery maps to `ToolPermissionDenied` rather than
  `ToolExecutionError`: the adapter refusing is the adapter exercising authority
  the caller does not have, and telling the caller to retry would be wrong.
