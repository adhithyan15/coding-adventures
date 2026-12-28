### Searches pass over positions that cannot begin a match

- An unanchored search passes over positions where no match can begin: when no
  thread is alive and no match is recorded, it jumps to the next character
  that may begin one. For a `search` pattern that cannot match empty and
  starts with a character, a set or a list of words.
- Nothing but the time changes. A passed position is charged what running it
  would have cost, and never past a budget, so answers, every field of
  `Usage`, and the resource and point of every budget error are the same.
- `has_start_skip()` says whether it applies to a pattern. SAFEX21 §5.2
  describes it.
- The skip is off at a step where a thread went on, where the memo of dead
  states may prune, when the start threads exceed `max_live_threads`, while a
  trace is recorded, and when a budget cannot pay for a position.
- Tests: walking against skipping on generated patterns and texts and every
  smaller budget, with six broken variants as negative controls; the byte scan
  against a walk over `char`s; a refused search does not get slower as the
  text grows.
