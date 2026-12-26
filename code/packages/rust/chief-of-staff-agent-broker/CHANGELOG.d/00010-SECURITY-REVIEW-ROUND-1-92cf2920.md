- Security review round 1:
  - a refused commit is followed by `AbandonAppend`;
  - the descriptor tripwire scans up to the open-file limit, not just the
    next descriptor;
  - the README says plainly that the daemon, which supplies definitions,
    is not defended against.
