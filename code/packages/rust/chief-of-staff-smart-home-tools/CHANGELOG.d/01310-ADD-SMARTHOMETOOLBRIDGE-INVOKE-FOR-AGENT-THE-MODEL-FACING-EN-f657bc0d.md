- Add `SmartHomeToolBridge::invoke_for_agent`, the model-facing entry point,
  which enables the D18S S-I7 output walk. `invoke` is unchanged and still
  serves non-agent callers, including the audit and access-review readers that
  report on principals by design.
