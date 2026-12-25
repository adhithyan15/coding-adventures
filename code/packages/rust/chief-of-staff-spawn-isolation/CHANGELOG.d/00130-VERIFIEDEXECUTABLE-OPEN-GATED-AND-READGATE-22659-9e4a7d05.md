- `VerifiedExecutable::open_gated` and the `ReadGate` trait (#22659): a gate
  asked before each read made while hashing. It can delay or fail a read,
  never see or supply bytes; tests use it to stall the hash.
