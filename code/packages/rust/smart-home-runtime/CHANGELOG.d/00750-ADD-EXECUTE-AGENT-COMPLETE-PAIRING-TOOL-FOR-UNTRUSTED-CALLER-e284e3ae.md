- Add `execute_agent_complete_pairing_tool` for untrusted callers (owner-only,
  session-bound credential reference, trusted clock, no Online transition) and
  `bind_pairing_credential` for trusted code, plus the
  `PairingCredentialNotBound` error (#22154). Trusted pairing services keep
  using `execute_complete_pairing_tool`, unchanged.
