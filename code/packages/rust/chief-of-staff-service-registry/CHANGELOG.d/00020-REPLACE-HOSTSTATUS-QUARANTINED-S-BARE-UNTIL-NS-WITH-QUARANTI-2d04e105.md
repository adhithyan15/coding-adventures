- Replace `HostStatus::Quarantined`'s bare `until_ns` with `QuarantineDeadline`,
  which names the daemon run that set it and makes `Permanent` a variant rather
  than a `u64::MAX` sentinel.
