- Add `RestartLedger` and `RestartWindow`, and take the ledger whole in
  `HostObservation::new` in place of the loose `restart_count` /
  `last_restart_ns` pair. Restart bookkeeping now travels as one value, so an
  observation cannot carry part of it and drop the rest.
