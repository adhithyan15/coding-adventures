---
category: Repo policy / workflow reminders
---

# A verified archive index must precede source unlink and support restart recovery

The relocation helper originally removed every test harness before publishing
its final index. A process crash during that loop could leave some originals
missing and the rest present, while the restart logic only recognized a
completed final index. The temporary prearchive record had no final archive
hash, so it could not authorize recovery.

After full extraction and member verification, publish the final archive and
an immutable index containing the archive hash, size, and complete path/mode/
size/hash mapping before unlinking any original. Recheck every present source
copy before the first unlink; if one changed, preserve all copies. On restart,
verify the committed archive and every still-present member first, treat
already-missing members as prior completed unlinks, and remove only matching
remaining copies. Keep post-unlink verification in a separate append-only
receipt so the committed index is never rewritten. A transaction with no
verified final index is not permission to remove sources.

Exercise actual process crashes before index publication, after publication,
midway through unlink, and after unlink before the post-unlink receipt. Restart
each isolated fixture and check that archive, index, source sizes, modes, and
hashes remain recoverable. Also alter one remaining source and verify recovery
aborts before deleting any copy. The producer's exclusive lock only prevents
cooperating producer processes; the build-owner check still has a TOCTOU gap
with unrelated Cargo jobs. Require scheduler-confirmed exclusive build
ownership and state that limitation plainly.
