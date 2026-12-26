- Charge every retry of an unfulfilled start claim, launch or restart, to both
  the window and the lifetime restart counter. Only a genuine first launch, from
  `Stopped` or from no record at all, is free. Claim retries previously spent
  nothing, and `Starting` with no process id is a fixed point, so a host that
  kept inspecting as absent restarted without limit.
