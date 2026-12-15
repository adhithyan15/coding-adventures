# Unreleased — Native request audit receipt

- Add pure `nativeaction.MakeNativeRequestReceipt` and explicit caller Request
  types. Bind both phase keys and every expected source, step and original
  product identity/full mode to one completed native snapshot; refuse mismatch.
- Count both phase recipe/preimage budgets and the whole canonical document
  before new key/output buffers. Keep the output at most 256 KiB including LF.
  Preserve MapNativeAction behavior and legacy nativecapture receipt bytes.
- Add full normative-byte fixtures and mismatch/refusal controls. This is a
  completion-time producer assertion, with no native execution, CLI/consumer,
  cache/skip, site, Warrant, or SDK activation or authority claim.
