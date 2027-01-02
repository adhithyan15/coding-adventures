## Unreleased: control profile and name validation

### Added

- The `control/v1` profile: `guards`, `refusals` and their rules.

### Security

- `control/v1` names outside `state_machine::names` are refused with
  `StateMachineMarkupError::InvalidName` (#22776).
- Inline tables nest at most 8 deep (`NestingTooDeep`); deep nesting could
  overflow the stack.
- A value continued over many lines is scanned once, not once per line.
