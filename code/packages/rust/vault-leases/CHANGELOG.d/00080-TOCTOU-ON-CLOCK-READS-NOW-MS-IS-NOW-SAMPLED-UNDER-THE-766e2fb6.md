- **TOCTOU on clock reads**: `now_ms()` is now sampled *under* the
  mutex in `issue` / `renew` / `read` / `consume` so the expiry
  comparison is consistent with concurrent operations. Previously
  the clock was read before the lock was acquired; under
  contention this widened the window during which an
  already-expired lease could be acted on.
