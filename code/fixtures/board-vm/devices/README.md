# Board VM device API contract

`api.json` is the language-neutral list of the device layer proposed in
[BVM26](../../../specs/BVM26-device-abstractions.md): handles, the bus
transaction, devices and their options and channels, kinds, actuator load and
state, the system, `schedule` and the tick, operators, rules, errors and the
refusals that must send nothing. The Python, Ruby, Elixir, Lua and AWK packages
will each be tested against it. None of them exists yet.

It sits below those packages and above nothing: it is data.

| File | What it is |
| --- | --- |
| `api.json` | the contract |
| `api.schema.json` | its shape (JSON Schema, a small subset) |
| `check_api.py` | schema, invariants `I01`-`I20`, and agreement with the spec's tables |
| `test_check_api.py` | negative controls: each rule must reject a broken fixture |

## Reading it

- Names are neutral. Each language spells them its own way (`System`,
  `DeviceSystem`, `bvm_system`).
- Every number carries a `unit`; a name ending in a unit's suffix (`_ms`,
  `_mv`, `_c`, `_g`, `_pa`, `_rh`, `_raw`, `_permille`, `_dps`, `_hz`) must
  agree with it.
- A channel is `(integer, unit, scale)` and its value is `integer / scale`.
  Every channel declares its scale and its range, and a channel name has one
  unit and one scale whichever part reports it. Its typed accessor is the
  channel name plus the unit's suffix (`humidity_rh`).
- A numeric input has a `range` (`min`/`max`, `one_of`, or `values`); a bytes
  input has a `length`. `limited_by: board_table` means the board's table
  narrows the range further.
- `"open": "OQ-..."` means **the spec does not say**. The question is in
  `open_items`. A package must not test or promise a value marked open. To
  close one: decide it in the spec, then replace the mark and delete the
  question. A mark may carry a `proposed` value; it is still open. One is
  left: the I2C operation bound, which waits for the owner (BVM26 question
  15).
- Every actuator declares `load` (`indicator` or `power`) and has no default.

## Using it

```bash
python3 check_api.py                 # "api.json: ok", or a list of problems
python3 -m unittest test_check_api   # the checker's own tests
```

A package test loads the file and compares its public surface with it:

```python
import json

api = json.load(open("code/fixtures/board-vm/devices/api.json"))
led = next(d for d in api["devices"] if d["name"] == "led")
print([o["name"] for o in led["options"] if o.get("required") is True])
# ['active', 'load', 'safe']
```

## Limits

- The checker compares these with the spec's tables: error kinds, effects and
  the session kinds they come from; operator names and inputs; kind channels;
  driver names; tick fields; every channel's unit, scale and range; every
  device option's values; unit suffixes; state shapes; driver features; rule
  names. The rest (handle and bus ranges, schedule and retry limits, error
  fields, refusals) is in the spec's prose and was transcribed by hand.
- The session kinds of BVM04h are a list inside `check_api.py`, not read from
  that spec. If BVM04h gains a kind, add it there.
- A change to the spec alone does not re-run this `BUILD`; run it after editing
  BVM26.
- The validator implements only the keywords the schema uses and rejects any
  other.
