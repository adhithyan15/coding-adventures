---
category: Testing & coverage
---

# Do not rebuild pinned executables while replay tests are running

The medical ADJ integration suite pins its two native executables at setup.
Starting a rebuild concurrently replaced `adj-verify` midway through that
suite, correctly triggering the executable-drift guard in two tests. Finish
builds before dependent integration runs. Parallelize independent checks, not
a binary mutation with a test that explicitly requires those bytes to stay
fixed. Keep the pin check; the failure is useful evidence that it works.

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
