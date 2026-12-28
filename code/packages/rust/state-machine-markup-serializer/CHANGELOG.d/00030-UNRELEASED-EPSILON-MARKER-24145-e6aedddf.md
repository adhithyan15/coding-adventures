## Unreleased epsilon moves are not an event name (#24145)

### Security

- An epsilon move is written as `epsilon = true`. It was written as
  `on = "epsilon"`, the same text as an event of that name.
