- This closes a real hole rather than adding depth. `set_desired_state` was
  reachable through this entry point with a peer `requested_by`: the write
  landed, attributed to the named peer, and the call returned `ok: true` --
  the output walk never fired, because the tool declares its output shape and
  the forged identity sat in a field the schema permits. The regression test
  reads the record back through the non-agent entry point, so it fails if the
  write ever lands again.
