- A host's broker is held as the launcher's `BrokerChild` (D18S P2.8b-2).
  Ending it, seeing its exit and reporting its id are therefore the same
  code on every OS, and on Windows the broker is the applier's
  `ConfinedChild`. Nothing else changes.

