### Changed

- Documented that in-doubt reporting survives only a caught unwind with the same
  `Outbox`; a process death needs a durable ledger.
- The `TableMachine` test treats an effect in doubt as a person's matter, never
  a requeue.
- EM-P7 now rejects a loop that accepts a late result; every mutant loop differs
  from a sound replica by one flaw.
