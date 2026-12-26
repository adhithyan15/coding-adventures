- Added `smart_home.get_safety_brief`, a read-only Chief adapter tool that
  composes existing D23 runtime, authorization, command-risk, remediation, and
  controller-handoff signals into a go/no-go safety brief without owning
  smart-home state.
