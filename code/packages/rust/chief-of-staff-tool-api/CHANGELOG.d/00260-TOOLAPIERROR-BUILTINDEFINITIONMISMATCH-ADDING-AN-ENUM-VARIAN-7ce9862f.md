- `ToolApiError::BuiltinDefinitionMismatch`. Adding an enum variant is
  technically breaking for exhaustive matches on `ToolApiError`; all 18
  in-repo dependents compile unchanged.

