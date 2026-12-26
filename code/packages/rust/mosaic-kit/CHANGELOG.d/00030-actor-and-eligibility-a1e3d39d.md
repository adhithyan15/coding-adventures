## Who caused an event, and one eligibility rule (UI96 brick 8)

- **Breaking:** `DispatchSink<A>::dispatch` now takes `&Actor<A>`: `Person`, or
  `Agent` with a stamp only the agent surface that declares it can construct.
  `NoAgent` for an application that binds none.
- `eligibility`, `is_presented` and `Ineligible`: the one rule a person's press
  and an agent's request both ask (hidden, disabled, lost label, behind a
  modal).
