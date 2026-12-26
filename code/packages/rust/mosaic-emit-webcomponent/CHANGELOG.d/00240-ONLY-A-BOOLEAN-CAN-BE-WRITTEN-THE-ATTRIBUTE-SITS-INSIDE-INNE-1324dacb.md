- **Only a boolean can be written.** The attribute sits inside `innerHTML`,
  so the ternary guarantees that only the literals `'true'` and `'false'` can
  land in it, whatever the value is.
