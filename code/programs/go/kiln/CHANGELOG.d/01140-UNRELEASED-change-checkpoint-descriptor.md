# Unreleased — Pure supplied-history checkpoint descriptor

- Add `change_shards.checkpoint` to associate a complete sorted inventory of
  supplied immutable shard names/sizes/SHA-256 digests with unchanged existing
  snapshot bytes. Full replay remains mandatory; every original shard remains
  retained and generated descriptor/snapshot bytes remain uncommitted.
- Admit exact built-in inputs into one stable private capture before hashing
  or replay. Use shared standard JSON settings for count-only preflight and
  admit both explicit complete-output budgets before allocating the snapshot.
  Output bounds do not claim peak-memory or replay-scratch limits.
- Cover byte identities, notes/formatting, DAG refusals and explicit joins,
  hostile input types, Unicode, input/output boundaries and measurement failures
  in a selected dedicated test suite. Extend the existing workflow's filters
  and contract-test step with an explicit file guard, preserving native,
  compiler, failure and CAS controls.
- Add no CLI writer, CAS transfer, snapshot loader, replay shortcut, cache
  permission, history pruning, native authority or processing-speed claim.
