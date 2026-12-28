## A press asks the kit's rule and says it was a person (UI96 brick 8)

- `Mounted::press` uses `mosaic_kit::eligibility` and dispatches
  `Actor::Person`. It is generic over the agent stamp, so it cannot say
  anything else.
- `Ignored` is now `mosaic_kit::Ineligible`, which adds `Unnamed` and
  `Blocked`.
