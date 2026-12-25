## Unreleased: control profile and name validation

### Added

- The `control/v1` profile: `guards`, `refusals` and their rules.

### Security

- `control/v1` names outside `state_machine::names` are refused with
  `StateMachineMarkupError::InvalidName` (#22776).
