## 0.1.0

- Initial neutral conformance corpus `event-loop-v1` (26 declarative finite
  mock-source/handler trace vectors): source/handler registration ordering,
  collect-before-dispatch barrier, immediate `Exit` suppression, next-iteration
  `stop` and `StopHandle` semantics, empty-poll idle progression, reset on
  repeated `run`, zero-handler loops, and finite budget/error rejections.
