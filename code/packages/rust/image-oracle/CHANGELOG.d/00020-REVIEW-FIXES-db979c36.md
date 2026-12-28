## Review fixes

- A supported case whose reference says damaged is `inconclusive`, not
  `rejected`.
- The prefix check tries every prefix and ranks crash over mismatch over false
  accept; it returns `PrefixFinding`, and `restart_twin` returns a detail.
- Known-list rows gain a detail column that the failure must not exceed.
- Exploit tests strengthened; BUILD runs the capability analyzer.
