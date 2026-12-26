- Tighten `bind_pairing_credential`: it now requires the expected bridge id,
  the owning principal and the trusted time, and refuses a missing or foreign
  session (same error), a bridge mismatch, an expired or non-pending session,
  and an already-bound reference. Adds `PairingSessionBridgeMismatch` and
  `PairingCredentialAlreadyBound`.
