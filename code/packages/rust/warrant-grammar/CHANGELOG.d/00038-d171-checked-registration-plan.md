### Added (D171a)

- Exposed a bounded checked registration planner for host evidence consumers.
  It preserves generated suite order and distinguishes complete source-call
  membership from profile-filtered telemetry operations. The planner validates
  the exact source and raw bindings context and derives state-role identities
  internally. Interned call sets and deterministic work accounting are bounded.
  Vector-table registrations come from checked Warrant declarations; TFV
  payload validation remains in the producer. The planner does not report
  execution outcomes or proof strength.
