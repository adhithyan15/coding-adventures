- **The base-deny plan model** (D18S S-I1a, S-P2, S-P3; #13980 P2.1).
  - `SandboxPlan.base` is a `BasePolicy` built from the OS alone, never from
    the manifest. It holds the deny-all primitives in install order, plus
    `principal_model` and `broker_topology`. A zero-capability agent
    therefore gets the full base, not an empty plan, and an empty plan would
    have meant "install nothing".
  - `SandboxCoverage::Unsupported` exists.
  - `SandboxPlan::launch_preconditions()` reports every reason a plan may not
    launch, all at once. It re-derives the plan rather than trusting its
    public fields:
    - the base must equal `BasePolicy::for_os(plan.os)`;
    - every rule must be for the plan's OS, and equal to its capability's
      lowering;
    - the coverage verdict comes from the re-derived rule.

    The refusals are `MissingBasePolicy`, `BasePolicyMismatch`,
    `SharedBroker`, `AdvisoryRule`, `UnsupportedRule`, `RuleForAnotherOs`,
    `RuleMismatch` and `NoKernelBoundary` (the portable target).
    `run_with_kernel_sandbox` refuses before installing anything. `Ok` means
    launchable as written, not enforced (S-P4). The set of rules is trusted,
    so the enforcer must lower from the signed manifest itself.
  - `SandboxPlanSummary` gains `unsupported_rules`,
    `base_primitives_required`, `base_installed` (always `false` until the
    appliers land), `principal_model` and `broker_topology`.

### Changed

