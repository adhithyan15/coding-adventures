## [Unreleased] — Consume incoming register snapshots at full safepoints

- Route both Linux x86-64 paced safepoint exports through the validated early
  register snapshot when policy selects ordinary full nonmoving collection.
  Preserve caller/global roots while excluding compiled collector scratch.
- Preserve pacing, minor attestation, compacting dispatch and other-platform
  behavior. Refuse an invalid snapshot without freeing objects.
- Add actual naked safepoint callers with R12 liveness, safe payload membership
  checks, batch reclamation and finite root-input geometry observations. Keep
  the original Twig 13-byte assertion unchanged.
