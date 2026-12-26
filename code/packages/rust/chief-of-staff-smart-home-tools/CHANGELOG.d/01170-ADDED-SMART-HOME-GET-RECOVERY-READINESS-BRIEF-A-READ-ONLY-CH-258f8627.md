- Added `smart_home.get_recovery_readiness_brief`, a read-only Chief adapter
  that composes existing D23 recovery, service-execution safety, activation
  rollback, observability, guardrail, compliance, attestation, evidence, and
  exception summaries into one return-to-normal readiness packet without
  dispatching commands or owning smart-home state.
