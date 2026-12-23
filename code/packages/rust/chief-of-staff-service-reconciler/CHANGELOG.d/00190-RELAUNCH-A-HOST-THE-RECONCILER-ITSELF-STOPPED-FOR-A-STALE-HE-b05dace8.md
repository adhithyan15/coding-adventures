- Relaunch a host the reconciler itself stopped for a stale heartbeat (D18R R2b).
  The stop persists `Restarting` with the process still recorded; the clean
  exit code 0 that follows was read by `on-failure` as a deliberate exit, so the
  host stayed stopped while its desired state was Running (#22137). An exit seen
  under that marker is now relaunched regardless of exit code and policy, and is
  charged to the restart budget once, at the relaunch.
