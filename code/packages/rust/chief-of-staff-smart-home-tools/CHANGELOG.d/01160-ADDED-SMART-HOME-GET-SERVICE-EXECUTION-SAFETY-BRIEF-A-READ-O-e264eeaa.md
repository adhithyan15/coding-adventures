- Added `smart_home.get_service_execution_safety_brief`, a read-only Chief
  adapter that composes existing D23 service-execution readiness, safety,
  runtime-pressure, authorization, command-risk, and capability-grant evidence
  into one go/no-go packet without dispatching commands or owning smart-home
  state.
