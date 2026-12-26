- **LOW**: a greedy matcher missed a plain echo of a secret that itself
  contains `%25` or `\\`. The matcher now tracks every live reading, capped at
  16.
