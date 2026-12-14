---
category: Repo policy / workflow reminders
---

# An interrupted replay needs both a commit count and final blob comparison

A measured sparse checkout still contains a large Git index. Replaying 22
commits took longer than an initial 180-second batch budget, so the owner
gracefully interrupted only its own Git process before timeout. The index was
clean, no lock or CHERRY_PICK_HEAD remained, and seven commits stayed in the
sequencer. In this observed state `cherry-pick --continue` advanced past the
first unstarted todo entry. A strict range count caught 21 commits instead of
22 and a final source comparison found the missing helper-coverage file.

Retain the interruption and raw outputs; do not abort, reset or force away
progress. Reconcile original commits against completed replay commits and
final tracked blob identities. Replaying exactly the omitted coverage-only
commit restored all 22 owned changes; record the ordering change explicitly.
Budget subsequent batches from measured cost. Controller/setup diagnostics
must remain separate from product regressions and validation evidence.
