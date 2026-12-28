- Added `smart_home.get_recovery_brief`, a read-only Chief adapter tool that
  composes existing D23 incident, authorization, command-risk, runtime,
  desired-state, state-transition, supervision-remediation, and remediation-plan
  signals into one recovery-stage packet without owning smart-home state.
