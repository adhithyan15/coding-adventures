### [Unreleased] KILN22 slice 4b follow-up: evidence held by name (#23740)

- `EvidenceRemoved` names each base `property` test found in another action,
  and each base fuzz target found in another action (with or without the
  `fuzz target ` prefix) or left in `fuzz` without it. A placeholder in the
  old place no longer passes on the count alone (CWE-693).
