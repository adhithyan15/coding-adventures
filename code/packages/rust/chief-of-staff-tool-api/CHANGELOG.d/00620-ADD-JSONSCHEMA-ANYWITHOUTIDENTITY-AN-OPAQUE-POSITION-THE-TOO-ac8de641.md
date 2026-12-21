- Add `JsonSchema::AnyWithoutIdentity`: an opaque position the TOOL declares
  carries no agent identity. Accepts the same arbitrary structure as `Any`,
  but is walked with the strict `names_an_agent` vocabulary instead of the
  narrower `value_key_names_a_peer` one.
