- Registering a definition under a built-in tool id now requires it to match the
  catalog entry, with a new `ToolApiError::BuiltinDefinitionMismatch`. Without
  it, the schema a tool is validated against was a property of whichever
  `ToolDefinition` reached `register`, not of the tool id -- so anything holding
  a registry could register `vault.request_direct` with `output_schema: None`
  ahead of the vault binding -- `DuplicateToolId` already blocked replacing an
  entry, so the hole was getting in first, not overwriting -- silently
  disabling the output validation the vault binding's "no secret return
  channel" rests on, while the registry looked entirely normal. Only ids
  the catalog claims are constrained; smart-home and host-local tools are
  untouched.

  This is a **behaviour change for anything that registered a look-alike under a
  real built-in id.** One existed: this crate's own test fixture reused
  `artifact.create` with a different description and output schema. It is now
  `test.artifact_create`, which is what it always should have been -- a
  synthetic tool testing the runtime had no business claiming a catalogued id.

### Added

