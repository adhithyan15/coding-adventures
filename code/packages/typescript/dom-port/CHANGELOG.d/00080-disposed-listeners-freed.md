## Unreleased

- Security (CWE-407, CWE-770): disposing a listener left an empty list for its
  event type, and every later `listen` walked all of them (20,000 pairs: about
  1 s, four times more per doubling). Empty entries are now deleted and the
  per-target count is kept, not added up. `control.listenerTypes(target)`
  shows how many types have a listener.
