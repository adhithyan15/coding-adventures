- Added `smart_home.get_service_execution_readiness_brief`, a read-only Chief
  adapter tool that composes existing D23 controller handoff, command-risk,
  authorization-gap, and capability-grant signals into one Home
  Assistant-style service execution gate without dispatching commands or owning
  smart-home state.
