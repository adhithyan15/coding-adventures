### Unreleased — fixed Go compiler contract experiment

- Specify KILN09's fixed provider/consumer experiment using Go's split complete
  compiler and linker archives. Compare full compiler bytes and complete
  explicit consumer context, including actual compiler and runtime archive
  bytes, before deciding whether the fixture needs a second consumer compile.
- Require unchanged compiler bytes for a noinline implementation edit and
  changed compiler bytes for independent inline, generic, constant and layout
  edits. Every accepted variant still relinks and executes its expected result.
- Require an actual linker fingerprint refusal when stale consumer bytes are
  paired with the changed inline provider, without disabling normal checks.
- Keep the context gate pure and the fixture runner injected. Host archive,
  filesystem, process, capture and timeout effects belong to an explicitly
  selected native adapter using a verified Go 1.26.1 SDK and private session.
  Unit traces and real fixture observations remain distinct evidence. No
  sandbox, hermetic-read, production cutoff, cache or Warrant claim is added.
