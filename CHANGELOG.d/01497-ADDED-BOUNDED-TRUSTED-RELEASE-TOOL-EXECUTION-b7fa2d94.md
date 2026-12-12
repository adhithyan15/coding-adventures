### [Added] Bounded trusted release tool execution

- Add explicit trusted host-tool supervision with deadline and aggregate output limits, separate complete output, fixed refusals and process-group cleanup before leader reaping. Require exclusive POSIX child ownership.
- Add harmless abnormal-exit, overflow, timeout, preflight and cleanup controls. The utility is not a candidate sandbox, does not replace daemon-resource cleanup and grants no release qualification.
