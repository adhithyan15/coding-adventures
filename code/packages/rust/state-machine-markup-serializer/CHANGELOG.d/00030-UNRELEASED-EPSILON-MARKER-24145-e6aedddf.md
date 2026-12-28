## Unreleased epsilon moves are not an event name (#24145)

### Security

- An epsilon move is written as `epsilon = true`. It was written as
  `on = "epsilon"`, the same text as an event of that name.
- `matcher` is written for transducers only. A DFA, NFA or PDA definition that
  carries one is invalid; it is written with `on = ""`, so that reading it fails
  instead of the edge becoming an epsilon move.
