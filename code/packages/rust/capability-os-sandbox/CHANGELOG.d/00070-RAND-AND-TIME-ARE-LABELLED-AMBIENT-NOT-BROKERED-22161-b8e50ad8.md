- **`rand` and `time` are labelled `ambient`, not `brokered`** (#22161,
  D18S S-P1a). Every applier already gave every agent the OS random source
  and the clock, so the plan's "brokered" was false. There is a new
  `SandboxCoverage::Ambient` and a `SandboxPlanSummary::ambient_rules` count;
  the primitives are `<os>.base.ambient_entropy` and
  `<os>.base.ambient_clock` on every platform, Portable included. Such rules
  still launch, restrict nothing, and are counted neither as brokered nor as
  native. An agent without these capabilities is not deterministic.
