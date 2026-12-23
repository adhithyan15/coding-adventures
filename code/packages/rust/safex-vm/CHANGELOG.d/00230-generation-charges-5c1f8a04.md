### Input generation: work that was not charged

- Checking a derivation against its windows copied the whole pattern once per
  window, so `examples` was quadratic in their number. Only the window's
  subtree is copied now, and the copy and its compile are charged.
- A pad that would not fit the text cap is no longer built.
- Searching for a stop is charged for the stop bytes it compares.
- Character classes are charged for looking through the readable ranges, and
  for the map that renames classes.
