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
| `check_api.py` | schema, invariants `I01`-`I14`, and agreement with the spec's tables |
| `test_check_api.py` | negative controls: each rule must reject a broken fixture |

## Reading it

- Names are neutral. Each language spells them its own way (`System`,
  `DeviceSystem`, `bvm_system`).
- Every number carries a `unit`; a name ending in `_ms`, `_mv`, `_c`, `_g`,
  `_permille`, `_dps` or `_hz` must agree with it.
- `"open": "OQ-..."` means **the spec does not say**. The question is in
  `open_items`. A package must not test or promise a value marked open. To
  close one: decide it in the spec, then replace the mark and delete the
  question.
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

- The checker compares error kinds and effects, operator names, kind channels,
  driver names and tick field names with the spec. Option names and ranges are
  not in spec tables, so those were transcribed by hand and need review.
- A change to the spec alone does not re-run this `BUILD`; run it after editing
  BVM26.
- The validator implements only the keywords the schema uses and rejects any
  other.
