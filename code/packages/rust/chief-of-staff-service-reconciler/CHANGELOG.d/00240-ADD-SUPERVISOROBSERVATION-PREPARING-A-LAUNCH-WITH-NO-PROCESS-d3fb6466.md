- Add `SupervisorObservation::preparing`, a launch with no process yet
  (#22681). For a wanted host the reconciler calls `HostSupervisor::start`
  again each tick until the launch is made, charging no further restart, and
  records a failure from that call as a failed start. A host no longer wanted
  is stopped instead.
