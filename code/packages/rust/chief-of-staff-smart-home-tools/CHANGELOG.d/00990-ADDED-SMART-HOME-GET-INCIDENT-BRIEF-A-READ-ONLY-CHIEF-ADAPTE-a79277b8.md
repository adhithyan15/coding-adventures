- Added `smart_home.get_incident_brief`, a read-only Chief adapter tool that
  composes existing D23 runtime pressure, authorization, command-risk,
  event-delivery, desired-state, state-transition, and supervision-remediation
  signals into one incident response packet without owning smart-home state.
