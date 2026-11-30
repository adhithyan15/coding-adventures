### Added (D171a)

- Exposed a bounded checked registration planner for host evidence consumers.
  It preserves generated suite order and distinguishes complete source-call
  membership from profile-filtered telemetry operations. Vector-table
  registrations come from checked Warrant declarations; TFV payload validation
  remains in the producer. The planner does not report execution outcomes or
  proof strength.
