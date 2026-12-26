- Added `smart_home.get_system_health_brief`, a read-only Chief adapter tool
  that composes existing D23 runtime, event, command, authorization,
  desired-state, transition, and supervision health signals into one system
  triage packet without owning smart-home state.
