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
| `check_api.py` | schema, invariants `I01`-`I23`, agreement with BVM26's tables, and with the kinds and codes of BVM04h and BVM01 |
| `test_check_api.py` | negative controls: each rule must reject a broken fixture; and a sweep that nudges every number, flag and named error |
| `bme280_reference.py` | the BME280 arithmetic of BVM26 section 10, in plain Python: exact integers, the calibration check `open` makes, and a width check after every step of a read |
| `bme280_vectors.json` | its vectors: the data sheet's worked example, ordinary readings, range and skip cases, hostile calibrations |
| `test_bme280_reference.py` | the vectors against the reference, against the data sheet's floating-point formulas, and against error kinds written by hand |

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
python3 -m unittest test_check_api test_bme280_reference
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

- **A spec-only edit does not run this `BUILD`.** The Go build tool maps a
  changed file to a package by its path, and to extra packages only through
  the inputs registered in the build tool's `repository_inputs.go`. This
  package is not registered there, so a change to BVM26, BVM04h or BVM01 alone
  rebuilds nothing here. Run the two commands above after editing any of the
  three. Registering them is a build-tool change and is not done.
- What the checker ties to BVM26's tables: error kinds, effects and the
  session kinds they come from; the board code table; what each operation
  raises and whether it exchanges frames; error field names; operator names
  and inputs; kind channels; driver names, features and largest read; tick
  fields; every channel's unit, scale and range; every option's unit, values
  and whether it is required; the bus, schedule and other numeric limits;
  unit suffixes; state shapes; rule names; the refusals of section 6; what
  follows `board_fault`, `internal` and `link`; the answer classes, the
  run-status table and the raw-authority exception; the latch rule's cases;
  and that the I2C bound stays a proposal while owner question 15 is open.
- Decisions that are text are compared with the spec's words too: the
  per-language spellings (forever, floor division, actuator state, the
  idempotence declaration), the PWM duties, a Reading's fields and methods,
  each device's kinds, the retried set, the exchange set, the session verb
  and the indicator-only rule for `safe="on"`.
- **How prose is read, and what that cannot catch.** A sentence is looked for
  only in the section that owns it (the spec is cut at that section's
  heading, which must appear once), and it must stand there exactly once.
  Text inside a code fence is not read, for headings, tables and sentences
  alike, so a fenced copy answers for nothing. The one exception is the
  `tick = { ... }` sketch, which is code: the spec may have exactly one, in
  one fence, under the composition heading. A
  list read out of prose must have exactly one match too. So a copy placed
  elsewhere, or earlier in the same section, cannot stand in for a sentence
  that changed, and rewording a checked phrase fails until the checker is
  told the new one. What a device must not be (`not_kinds`) is listed in the
  fixture, so removing that sentence fails as well. **Prose that contradicts
  a checked sentence cannot be caught mechanically**: a new sentence saying
  the opposite, in other words or without backticks, passes. Only a reader
  catches that.
- **Accepted limits.** The checker reads BVM26, BVM04h and BVM01 with line
  rules, not a Markdown parser. So it refuses the constructs it cannot read
  with confidence, reports each with its line, and does not compare a spec
  that has one:
  - an HTML comment (`<!--` anywhere, or `-->` outside a code fence), and
    any line of HTML: one whose first character, after up to three spaces,
    is `<`;
  - a line starting with three backticks or tildes that is not exactly a
    fence opener (the run and an optional info word) or its closer (the same
    character, at least as long, nothing else); a fence left open; a fence
    opener after a list or quote marker;
  - odd line breaks, anywhere, fences included: any control character other
    than line feed, tab and the carriage return of a CR LF pair, and U+2028
    and U+2029. Lines are split only at a line feed;
  - a heading that is not a plain `#` line at the margin: a setext underline
    or bare rule (a line of only `=` or `-`), a heading indented one to
    three spaces, a `#` run followed by a tab;
  - a link-reference definition (`[label]: ...`), comments written that way
    included;
  - an indented code block: any line indented four spaces or a tab after a
    blank line, a heading or a closed fence, outside a fence. That also
    forbids an indented paragraph inside a list item.

  Anything else a renderer hides or reflows is a known limit; the list above
  is where the line is drawn, not a claim that nothing is beyond it. And
  prose that contradicts a checked sentence is uncatchable, as said above.
- What it ties to BVM01: every error code, every request a host can send
  (the `any` answer class) and every run status, by name and value. To
  BVM04h: every session kind.
- The sweep in `test_check_api.py` moves every integer by one, flips every
  boolean and swaps every named error, one at a time, and requires a
  complaint each time: 164 integers, 114 booleans and every error reference
  are held. Strings are not all held: 934 of 1,036 single-string changes are
  caught. The rest are argument and field names that appear only in the
  spec's prose (a rule builder's `source` and `output`, `module_bytes`), and
  free text such as `meaning`. Those were transcribed by hand.
- The checker refuses, and does not crash on, JSON with a duplicate key, a
  number too large to hold (`1e999`) or nesting deep enough to exhaust the
  stack.
- The validator implements only the keywords the schema uses and rejects any
  other.
- **`bme280_reference.py` is a test oracle, never a shipped implementation.**
  BVM26 has one implementation of each driver, in Rust (decided by the owner,
  2026-12-28). This file checks that driver against the data sheet's
  arithmetic. No language package may import it, copy it or compute a
  reading with it.
  `calibration` comes only from its open check; a step of a read that does
  not fit is `reading_out_of_range`. Its
  vectors' values are cross-checked against the data sheet's floating-point
  formulas (0.02 degC, 5 Pa, 0.01 %RH); the 32-bit pressure form differs from
  the floating-point one by up to 3.7 Pa in these vectors.

The [BMP388 compensation fixture](BMP388.md) exercises the separate benchmark sensor workload.
