## Unreleased — a background slice makes at most one waiting call

- **Behaviour change**, from the runtime and the device: a background slice
  also ends when a capability call that may have waited returns (BVM03,
  "Instruction Budget"). A background program of straight-line sleeps can
  no longer keep a poll from returning for its whole length; `STOP` is
  served between any two sleeps. Blink now takes three scheduled slices per
  lap (to each sleep, then the jump) instead of one.
- `MAX_FOREGROUND_INSTRUCTIONS` is documented as what it is: the largest
  admitted budget. The runtime rounds a budget up to a check point, so a
  foreground run executes at most `99,999 + L` instructions, `L` being its
  code length in bytes. README and BVMS-63c say the same.
- Tests: the reference model (`lap_model`) gained the rule, still sharing no
  code with the runtime. Six of the eight tests the runtime change broke
  passed again from the model alone. Two had assumed a slice count:
  `max_budget_uses_independent_finite_fixture` now follows the model through
  its three slices, and
  `idle_background_failure_retains_exact_custody_without_extra_traffic`
  polls through the slices the model says make no write before the one
  whose write fails. Negative control: with the rule removed from the
  model, eight of the 26 public tests fail.
