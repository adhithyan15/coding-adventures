- Enforce D18S S-I7 in `HostProfileRuntime::check_registration`: a tool whose
  schema names another agent cannot be registered into an agent host. New
  `HostRuntimeError::ToolNamesAnotherAgent` names the tool and the offending
  property. `tools_naming_another_agent` had existed as a conformance test
  since the S-I7 work and nothing consulted it.
