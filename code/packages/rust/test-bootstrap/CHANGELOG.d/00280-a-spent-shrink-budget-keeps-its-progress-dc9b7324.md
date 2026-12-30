## A cut shrink keeps its progress and says it was cut

### Fixed

- A shrinker that panics, or returns a value that no longer fails, now gives way to the last
  candidate the engine accepted (verified again) instead of the original. A shrinker that ran past
  the free witness re-asks used to lose all its progress.
- A verdict reached on a spent `max_shrink_steps` prints `best=` and says shrinking was cut. It no
  longer claims `minimal=`. CI mode says it was cut too.
