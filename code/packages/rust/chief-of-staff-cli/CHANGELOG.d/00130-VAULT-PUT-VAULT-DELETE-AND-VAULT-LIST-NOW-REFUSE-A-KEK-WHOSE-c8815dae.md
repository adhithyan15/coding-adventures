- `vault put`, `vault delete` and `vault list` now refuse a KEK whose
  directory is not owner-only (`chmod 700` it); see `open_chief_vault`
  (#22131). The vault test fixture makes its KEK directory `0700`.
