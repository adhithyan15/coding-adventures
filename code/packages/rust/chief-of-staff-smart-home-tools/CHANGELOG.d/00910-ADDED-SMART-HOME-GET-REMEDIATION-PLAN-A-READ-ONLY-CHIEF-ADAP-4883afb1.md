- Added `smart_home.get_remediation_plan`, a read-only Chief adapter tool that
  turns existing D23 runtime pending-work, audit, desired-state, state-transition,
  and supervision remediation signals into ordered operator steps without owning
  smart-home state.
