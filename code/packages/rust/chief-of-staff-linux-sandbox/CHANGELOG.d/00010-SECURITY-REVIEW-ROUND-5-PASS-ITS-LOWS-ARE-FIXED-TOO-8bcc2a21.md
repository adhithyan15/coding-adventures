- Security review round 5, PASS. Its LOWs are fixed too:
  - the listener's payload carries the sender's pid, and CONTINUE is
    answered only for that pid's `execveat`;
  - exec-once start failures are `ConfinementError::ExecOnce`.
