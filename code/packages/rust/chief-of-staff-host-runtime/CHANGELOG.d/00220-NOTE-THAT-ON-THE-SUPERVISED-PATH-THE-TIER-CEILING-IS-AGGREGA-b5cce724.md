- Note that on the supervised path the tier ceiling is aggregate: the runtime
  keeps `tool_owners` and discards per-host `max_tier`, which only
  `HostProfileRuntime::check_registration` reads. With one package per tree the
  max-check is equivalent, but per-host tier enforcement does not exist here.

