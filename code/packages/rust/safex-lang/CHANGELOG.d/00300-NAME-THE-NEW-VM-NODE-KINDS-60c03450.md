# Name the new VM node kinds

- The separated-list checks (`split.rs`, `shape.rs`) list `Intersect` and
  `Except` beside the other node kinds this front end never lowers to, and
  refuse a list that holds one. No behaviour changes.
