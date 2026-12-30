- On Windows the broker's file access grants are recorded under
  `chief-of-staff/windows-grants`, so that entries a crash leaves behind are
  removed at the next launch (#22162). `StorageGrantLedger` is that
  namespace alone, and writes conditionally. A broker's end releases it and
  reports an entry that stayed. Breaking: on Windows `BrokerProgram::new`
  also takes the `GrantLedgerStore`; `BrokerChild::end`, `BrokerSlot::end`
  and both `discard`s return `Result`; `LaunchError::Confinement` carries a
  `ConfinementFailure` (container, path or namespace), so `LaunchError` and
  `RelayEnd` are no longer `Copy`.
