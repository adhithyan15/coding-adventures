- A broker's grant ledger and revoke failures are reported (#22162):
  `ProcessSupervisorError` gains `BrokerLedger` and `BrokerStaleAccess` for a
  launch refused over them, and `BrokerRevoke`, reported once, when ending a
  broker could not take back its access entry.
