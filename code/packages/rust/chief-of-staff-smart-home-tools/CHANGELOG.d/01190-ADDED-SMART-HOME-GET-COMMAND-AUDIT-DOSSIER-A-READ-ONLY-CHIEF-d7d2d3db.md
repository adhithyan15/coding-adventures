- Added `smart_home.get_command_audit_dossier`, a read-only Chief adapter
  that joins command lifecycle, platform access-review, event-ops, and evidence
  ledger summaries into one command audit packet without dispatching commands,
  draining event queues, or owning smart-home state.
