- `port = 0` is accepted in `[orchestrator]` and `[smart_home]` and means any
  free port, chosen at bind time (D18, #22671). Two zero ports are not treated
  as a shared endpoint; a shared fixed endpoint is still refused.
