- Both paths resolve through one index, so they cannot disagree. A first
  version had `definitions` dedup with its own set while `execute` scanned each
  source independently: with `[A:{x,y}, B:{x}]` the offer path refused the
  whole surface while `execute("y")` still succeeded from A, and a duplicate
  within one source was invisible to `execute` entirely.
