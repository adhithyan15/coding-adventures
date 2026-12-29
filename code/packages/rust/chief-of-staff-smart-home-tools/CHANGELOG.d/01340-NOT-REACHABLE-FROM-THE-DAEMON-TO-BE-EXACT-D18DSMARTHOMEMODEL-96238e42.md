- Not reachable from the daemon, to be exact: `D18dSmartHomeModelTools`
  refuses any tool outside `PRODUCTION_SMART_HOME_MODEL_TOOLS`, which
  `set_desired_state` is not in. That allowlist was the only thing holding,
  and it lives in another crate -- so the guarantee now sits on the method
  whose name promises it, where a second caller inherits it.
