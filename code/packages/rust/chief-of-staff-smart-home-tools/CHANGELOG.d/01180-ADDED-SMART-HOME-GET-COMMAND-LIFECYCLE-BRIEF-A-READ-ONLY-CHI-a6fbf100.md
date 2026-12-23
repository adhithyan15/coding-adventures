- Added `smart_home.get_command_lifecycle_brief`, a read-only Chief adapter
  that joins D23 command-result, command-risk, authorization-gap,
  service-execution safety, recovery readiness, and runtime maintenance
  closeout signals into one command lifecycle gate without dispatching commands
  or owning smart-home state.
