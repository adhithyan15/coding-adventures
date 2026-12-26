- Close model-driven pairing trust holes (#22154, #22155). `complete_pairing`
  no longer accepts `vault_ref` or `completed_at_ms` (the closed input schema
  rejects both); the time is the trusted invocation clock and the credential
  reference is the one trusted code bound to the session, and only the
  principal that started a session may complete it (anyone else sees the same
  error as for an unknown session). A model-driven completion no longer marks
  the bridge Online or sets `last_seen`.
