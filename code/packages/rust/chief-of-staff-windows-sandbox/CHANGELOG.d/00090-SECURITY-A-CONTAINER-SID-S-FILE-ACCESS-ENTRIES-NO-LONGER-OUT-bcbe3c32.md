- **Security: a container SID's file access entries no longer outlive its
  agent** (#22162). A durable grant ledger records each entry before it is
  added. Preparing an agent removes what an earlier run left, including
  entries its plan no longer grants, and refuses a corrupt ledger or an entry
  it cannot remove. The image entry is now removed when the agent is
  released. `ConfinedChild::release` reports removal failures.
  Breaking: `prepare_verified` and `prepare_verified_broker` take a
  `GrantLedgerStore`, and a second preparation of a running agent is now
  refused at preparation, not at `spawn`.
  A path with nothing at it stays recorded. Records hold only plain drive
  paths, in order, and a drive letter that is remote or of unknown type
  refuses the launch. One daemon per state directory is assumed. Every save is conditional, so another writer's record is
  never overwritten. Breaking: `GrantLedgerStore` returns and takes
  revisions (`StoredRecord`, `SaveError`), `AccessList` gains `is_remote`,
  and `AccessError` gains `Unreachable`.
