- Refuse a peer-naming tool at REGISTRATION on an agent surface, not only at
  its output. The output walk is enough for a reader -- the handler runs and
  the walk withholds the answer -- but withholds nothing that matters for a
  tool that ACTS. `smart_home.set_desired_state` persists a caller-supplied
  `requested_by`; a caller of `SmartHomeToolBridge::invoke_for_agent` could
  commit a desired state attributed to any peer it named and be told `ok:
  true`. Refusing the definition is the last point at which a forged
  attribution can be prevented rather than merely unreported.
