- `vault.request_direct` returns JSON `null`. Its declared `output_schema` is
  `null` and the tool runtime validates handler output against the declared
  schema, so for the `output` field the "no secret return channel" property is
  enforced structurally rather than by handler discipline. A test registers a
  deliberately leaking handler under the real definition and asserts the runtime
  rejects it — and counts handler invocations, so the test cannot pass vacuously
  on arguments that failed input validation before the handler ran.
