---
category: Testing & coverage
---

# Repeatability within one second does not pin gzip archive timestamps

An installed-view compatibility baseline repeated twice identically, but a
later run differed only in the admitted artifact SHA256. Fixing Git author
and committer dates does not fix the gzip writer's wall-clock header. Two
fast repetitions can accidentally use the same second and hide that input.

Keep artifact identity admission strict. Preserve the old baseline and
reproduce its exact archive timestamp as an injected fixture clock, rather
than normalizing away the differing digest or weakening a production guard.
Compare the complete serialized result and refusals with identical inputs.
Future private baselines must explicitly retain the gzip clock in addition
to Git dates, or retain the original archive bytes themselves.
