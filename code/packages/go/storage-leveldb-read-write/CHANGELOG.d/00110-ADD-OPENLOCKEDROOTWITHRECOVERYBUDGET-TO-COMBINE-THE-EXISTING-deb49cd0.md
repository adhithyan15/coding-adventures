- Add `OpenLockedRootWithRecoveryBudget` to combine the existing locked
  owner and selected-WAL budget with one sorted, count-bounded recovery
  snapshot; the created LOCK entry counts toward the cap.
