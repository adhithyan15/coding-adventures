- Added `smart_home.get_command_resolution_brief`, a read-only Chief adapter
  that joins command audit, remediation plan, operator action, and closeout
  retention signals into one resolution packet without dispatching commands,
  draining event queues, or owning smart-home state.
