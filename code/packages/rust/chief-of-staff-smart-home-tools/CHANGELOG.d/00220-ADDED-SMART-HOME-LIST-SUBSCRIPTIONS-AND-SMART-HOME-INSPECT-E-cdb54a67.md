- Added `smart_home.list_subscriptions` and `smart_home.inspect_event_log`
  handlers over the D23 runtime read facade so Chief of Staff jobs can inspect
  event-stream backlog pressure and checkpointed event history without draining
  subscriptions.
