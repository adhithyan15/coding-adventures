- Fully schematizing those positions was rejected: a job `spec` and a
  `metadata` bag are open by design, and a schema enumerating their keys would
  be wrong the first time someone added one. The check moves from the declared
  shape to the actual value, so structure stays open and identity names do not.
