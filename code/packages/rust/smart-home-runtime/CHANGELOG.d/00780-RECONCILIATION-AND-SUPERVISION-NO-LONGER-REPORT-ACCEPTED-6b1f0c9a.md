- Desired-state reconciliation and supervision ticks no longer report
  `accepted` or write optimistic state when no `CommandDispatcher` is injected
  (issue 22674). Unmet targets return `NotDispatched`, published once until the
  target or result changes and remembered in the new
  `undispatched_desired_states` snapshot field. Adds `CommandDispatcher`,
  `NoCommandDispatcher`, `execute_command_tool_with`,
  `reconcile_desired_states_with` and `run_supervision_tick_with`. Setting a
  desired state that names a capability twice is refused
  (`DuplicateDesiredCapability`), and reconciliation uses only the first delta
  per capability in retained ones.
