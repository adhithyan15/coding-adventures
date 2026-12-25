## Unreleased

- Performance (CWE-407): `replaceChildren` walked the target's ancestors twice
  for every incoming child. It now walks them once for the whole call.
