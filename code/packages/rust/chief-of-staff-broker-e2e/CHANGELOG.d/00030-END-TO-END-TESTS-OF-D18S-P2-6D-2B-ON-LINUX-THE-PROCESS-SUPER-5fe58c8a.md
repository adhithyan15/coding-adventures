- End-to-end tests of D18S P2.6d-2b on Linux: the process supervisor, the
  real agent broker's serve loop, and a scripted host, as three processes.
  - A host's publish goes through its own broker into storage, as
    ciphertext at sequence 0.
  - Stopping the host ends its broker.
  - A killed broker ends its host.
  - A host that exits takes its broker with it.
  - A key file whose public half is not the channel definition's fails the
    launch before the host starts.
  - A reservation left pending by a previous broker is abandoned at launch.
  - A binding provider without durable bindings is refused.
