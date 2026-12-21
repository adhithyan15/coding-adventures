- Add optional Chief-owned Hue pairing over the shared durable controller. An
  owner-only injected KEK explicitly enables in-process Vault custody; pending
  sessions retain their principal and exact revision, transaction recovery runs
  before serving, and worker failure participates in coordinated shutdown.
