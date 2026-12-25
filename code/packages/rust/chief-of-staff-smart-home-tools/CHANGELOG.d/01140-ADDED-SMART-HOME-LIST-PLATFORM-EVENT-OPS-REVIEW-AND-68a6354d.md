- Added `smart_home.list_platform_event_ops_review` and
  `smart_home.get_platform_event_ops_review_summary`, read-only Chief adapter
  tools that roll up existing D23 event delivery, event log, and pending-work
  primitives without draining queues or owning smart-home state.
