- Evolve `code/specs/schemas/agent_manifest.schema.json` for v3 and add v3 cases
  to the capability-taxonomy gate. The schema is the contract a reviewer or a
  non-Rust consumer reads; leaving it at `enum: [1, 2]` with
  `additionalProperties: false` made a valid v3 manifest fail its own published
  schema, and made its tool surface invisible there.

