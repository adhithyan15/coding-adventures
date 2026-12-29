### Added

- `api.json`, the BVM26 item K1 contract: handles, bus transaction, devices,
  kinds, actuator load and state, system, `schedule`, tick, operators, rules,
  errors and refusals. Values the spec does not give are marked `open` and
  listed in `open_items`.
- `api.schema.json`, `check_api.py` (invariants `I01`-`I14`, spec-table
  agreement, standard library only) and negative-control tests.
