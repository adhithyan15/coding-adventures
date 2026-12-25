- On Windows the broker's file access grants are recorded in the daemon's
  storage, under `chief-of-staff/windows-grants`, so that entries a crash
  leaves behind are removed at the next launch (#22162). Breaking, on
  Windows only: `BrokerProgram::new` also takes the `StorageBackend`.
