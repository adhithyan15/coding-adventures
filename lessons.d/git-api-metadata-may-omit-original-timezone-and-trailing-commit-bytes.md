---
category: Repo policy / workflow reminders
---

# Git API metadata may omit original timezone and trailing commit bytes

Reconstructing a provider-created unsigned commit from GitHub's Git-data JSON
failed the canonical object hash check. The API rendered author and committer
dates in UTC and omitted trailing message bytes. The actual commit retained
`-0800` header offsets and two final linefeeds. All mismatching reconstruction
attempts were rejected before object import or local branch reconciliation.

Use ordinary Git transport to obtain the original object when API fields lose
serialization details. For a public repository, a bounded anonymous read can
disable credential helpers in an isolated child without changing global config
or TLS validation. Verify the exact object hash, tree and parents before import.
An identical file tree does not imply identical commit metadata or ancestry.
