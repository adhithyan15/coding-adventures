## 0.1.0

- A split inside one round of a repetition was invisible to the warning probe,
  so `explain` could say "issues: none found". One round of each such
  repetition is now probed by itself (`SFX-AMBIG-003-W`); what cannot be
  probed alone is `NOT ANALYSED`.
- A comparison that `explain`'s shared budget could not check now says to
  compile the pattern on its own.
- SAFEX20 §15.4 states the 32 MiB bound the test enforces.
