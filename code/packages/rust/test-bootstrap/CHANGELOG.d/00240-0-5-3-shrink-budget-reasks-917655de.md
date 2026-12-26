## 0.5.3 — the shrink budget keeps progress and holds for any Debug

- A shrinker may ask about the current witness again without spending a step.
  Before, a shrinker that restarted `shrink_int` on each part of a value hit
  its assertion once the budget was spent, and every step was thrown away.
- A `Debug` impl that prints every value alike can no longer bypass
  `max_shrink_steps`: the free answers are capped at the budget plus one.
