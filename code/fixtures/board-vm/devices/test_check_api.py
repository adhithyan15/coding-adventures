"""Negative controls for ``check_api.py``.

A checker that never says "no" proves nothing.  Each test below takes a fresh
copy of the real fixture, breaks one thing, and requires the checker to
complain *for that reason* (the message names the rule).  Think of testing a
smoke alarm with smoke, not by looking at it.

Nothing is patched: every breakage is an edit to a private parsed copy, handed
to ``check`` as text.
"""

from __future__ import annotations

import json
import unittest
from collections.abc import Callable

import check_api

API, SCHEMA, SPEC = (path.read_text(encoding="utf-8") for path in check_api.PATHS)


def pick(items: list, name: str) -> dict:
    """The entry called ``name`` (by ``name`` or ``id``)."""
    return next(i for i in items if name in (i.get("name"), i.get("id")))


def led_option(doc: dict, name: str) -> dict:
    return pick(pick(doc["devices"], "led")["options"], name)


def problems_after(edit: Callable[[dict], object]) -> list[str]:
    doc = json.loads(API)
    edit(doc)
    return check_api.check(json.dumps(doc), SCHEMA, SPEC)


def drop(items: list, name: str) -> None:
    items.remove(pick(items, name))


def add_state_value(doc: dict) -> None:
    variants = doc["actuator"]["state"]["variants"]
    pick(variants, "not_driven")["fields"] = [{"name": "value", "type": "boolean"}]


def channel(doc: dict, device: str, name: str) -> dict:
    return pick(pick(doc["devices"], device)["channels"], name)


def operator(doc: dict, name: str) -> dict:
    return pick(doc["operators"]["list"], name)


def rename_driver_kind(doc: dict) -> None:
    """Put back the defect: a driver kind called like a session kind."""
    pick(doc["errors"]["kinds"], "reading_out_of_range")["name"] = "out_of_range"
    pick(doc["errors"]["kinds"], "config")["session_kinds"].remove("out_of_range")


def brightness_on_a_gpio_only_device(doc: dict) -> None:
    pick(doc["devices"], "led")["handles"].remove("pwm_output")


def second_actuator_without_load(doc: dict) -> None:
    device = json.loads(json.dumps(pick(doc["devices"], "led")))
    device["name"] = "buzzer"
    drop(device["options"], "load")
    doc["devices"].append(device)


# Each control: the rule that must fire, a description, and the breakage.
CONTROLS: list[tuple[str, str, Callable[[dict], object]]] = [
    ("I01", "two errors with one name",
     lambda d: d["errors"]["kinds"].append(dict(pick(d["errors"]["kinds"], "busy")))),
    ("I01", "two devices with one name",
     lambda d: d["devices"].append(d["devices"][0])),
    ("I02", "an open mark with no question",
     lambda d: pick(d["handles"], "pwm_output").update(open="OQ-nowhere")),
    ("I02", "a proposal that hides its question", lambda d: d["open_items"].clear()),
    ("I02", "a question nothing refers to",
     lambda d: d["open_items"].append({"id": "OQ-orphan", "question": "?"})),
    ("I03", "a number without a unit",
     lambda d: pick(d["system"]["retry"]["fields"], "backoff_ms").pop("unit")),
    ("I03", "an argument without a unit",
     lambda d: d["handles"][0]["args"][0].pop("unit")),
    ("I03", "an undeclared unit",
     lambda d: d["devices"][0]["channels"][0].update(unit="kelvin")),
    ("I03", "a name and unit that disagree",
     lambda d: pick(d["rules"]["loop"]["args"], "pause_ms").update(unit="count")),
    ("I04", "a unit nothing uses",
     lambda d: d["units"].append(
         {"name": "furlong", "meaning": "unused", "suffix": None})),
    ("I05", "a scale that is not a power of ten",
     lambda d: d["devices"][0]["channels"][0].update(scale=256)),
    ("I06", "a numeric argument without a range",
     lambda d: pick(d["rules"]["loop"]["args"], "times").pop("range")),
    ("I06", "bytes of any length", lambda d: d["bus"]["transaction"]["steps"][0][
        "args"][0].pop("length")),
    ("I06", "an empty range",
     lambda d: pick(d["rules"]["loop"]["args"], "pause_ms").update(
         range={"min": 9, "max": 1})),
    ("I07", "led with no load", lambda d: drop(
        pick(d["devices"], "led")["options"], "load")),
    ("I07", "load that is optional",
     lambda d: led_option(d, "load").update(required=False)),
    ("I07", "load with a default",
     lambda d: led_option(d, "load").update(default="indicator")),
    ("I07", "load with another class",
     lambda d: led_option(d, "load").update(range={"values": ["indicator"]})),
    ("I07", "power without the link-loss gate",
     lambda d: pick(d["actuator"]["load_classes"], "power").update(
         requires_feature=None)),
    ("I07", "a new actuator without load", second_actuator_without_load),
    ("I08", "led demoted to a sensor",
     lambda d: pick(d["devices"], "led").update(role="sensor")),
    ("I08", "a sensor that can be set", lambda d: pick(
        d["devices"], "button")["methods"].append({"name": "set", "args": []})),
    ("I09", "a default on a required option",
     lambda d: led_option(d, "safe").update(default="off")),
    ("I09", "a default outside the values", lambda d: pick(
        d["system"]["options"], "on_error").update(default="retry")),
    ("I09", "a default outside its range", lambda d: pick(
        d["system"]["options"], "clock_check_ms").update(default=5)),
    ("I09", "safe that may only be off",
     lambda d: led_option(d, "safe").update(range={"values": ["off"]})),
    ("I09", "an actuator with no safe state",
     lambda d: drop(pick(d["devices"], "led")["options"], "safe")),
    ("I10", "state without an age", lambda d: pick(
        d["actuator"]["state"]["variants"], "driven")["fields"].pop()),
    ("I10", "not_driven claiming a value", add_state_value),
    ("I10", "not_driven as a bare value", lambda d: pick(
        d["actuator"]["state"]["variants"], "not_driven")["fields"].clear()),
    ("I10", "a state value that is a number", lambda d: pick(
        d["actuator"]["state"]["variants"], "driven")["fields"][0].update(
            type="integer", unit="permille")),
    ("I10", "no last_commanded",
     lambda d: pick(d["devices"], "led")["properties"].pop()),
    ("I11", "a kind without its channel",
     lambda d: drop(pick(d["devices"], "lsm6dsox")["channels"], "accel_z")),
    ("I11", "a transaction on no handle",
     lambda d: d["bus"]["transaction"].update(on="spi_device")),
    ("I11", "a rule needing a handle its device lacks", lambda d: pick(
        pick(d["rules"]["builders"], "follow")["args"], "output"
    ).update(handle="analog_input")),
    ("I11", "an unknown handle",
     lambda d: pick(d["devices"], "bme280")["handles"].append("spi_device")),
    ("I11", "a rule driving a sensor", lambda d: pick(
        pick(d["rules"]["builders"], "mirror")["args"], "output"
    ).update(device="button")),
    ("I12", "a raised error that does not exist", lambda d: pick(
        pick(d["devices"], "bme280")["methods"], "read")["raises"].append("oops")),
    ("I12", "a refusal naming no error",
     lambda d: d["refusals"][0].update(error="oops")),
    ("I12", "one session kind with two meanings", lambda d: pick(
        d["errors"]["kinds"], "link")["session_kinds"].append("usage")),
    ("I12", "a driver kind named like a session kind", rename_driver_kind),
    ("I12", "a session kind that maps nowhere", lambda d: pick(
        d["errors"]["kinds"], "internal")["session_kinds"].remove("unknown_label")),
    ("I12", "a session kind BVM04h does not have", lambda d: pick(
        d["errors"]["kinds"], "link")["session_kinds"].append("unplugged")),
    ("I12", "internal claiming nothing was sent", lambda d: pick(
        d["errors"]["kinds"], "internal").update(effect="not_sent")),
    ("I12", "a retried error that does not exist",
     lambda d: d["system"]["retry"]["retried"].append("oops")),
    ("I12", "an error field promised but not listed",
     lambda d: d["errors"]["always_present"].append("stack")),
    ("I13", "plain skip with an actuator",
     lambda d: d["system"]["on_error"]["with_actuator"].append("skip")),
    ("I13", "another on_error default", lambda d: pick(
        d["system"]["options"], "on_error").update(default="skip")),
    ("I14", "no schedule",
     lambda d: drop(d["system"]["methods"], "schedule")),
    ("I14", "optional count", lambda d: pick(
        pick(d["system"]["methods"], "every")["args"], "count"
    ).update(required=False)),
    ("I08", "an actuator that cannot be set",
     lambda d: drop(pick(d["devices"], "led")["methods"], "set")),
    ("I10", "a fourth state", lambda d: d["actuator"]["state"]["variants"].append(
        {"name": "maybe", "fields": []})),
    ("I10", "state of the wrong type", lambda d: pick(
        pick(d["devices"], "led")["properties"], "state").update(type="boolean")),
    ("I11", "an unknown device kind",
     lambda d: pick(d["devices"], "bme280")["kinds"].append("Barometer")),
    ("I11", "one channel with two units", lambda d: d["devices"][1]["channels"].append(
        {"name": "temperature", "unit": "g", "scale": 100,
         "range": {"min": 0, "max": 1}})),
    ("I11", "a rule naming no device", lambda d: pick(
        pick(d["rules"]["builders"], "when")["args"], "source"
    ).update(device="ghost")),
    ("I12", "a board code used twice", lambda d: pick(
        d["errors"]["kinds"], "board_fault").update(board_code=512)),
    ("I13", "skip lost without actuators",
     lambda d: d["system"]["on_error"]["without_actuator"].pop()),
    ("I13", "on_error values out of step", lambda d: pick(
        d["system"]["options"], "on_error")["range"]["values"].pop()),
    ("I14", "schedule arguments renamed", lambda d: pick(
        pick(d["system"]["methods"], "schedule")["args"], "count"
    ).update(name="ticks")),
    ("I15", "one channel with two scales", lambda d: pick(
        d["devices"], "analog")["channels"].append(
            {"name": "temperature", "unit": "degC", "scale": 10,
             "range": {"min": -400, "max": 850}})),
    ("I15", "a channel too wide for 32 bits", lambda d: channel(
        d, "lsm6dsox", "gyro_x")["range"].update(max=2**31)),
    ("I15", "a bool channel with a scale",
     lambda d: channel(d, "button", "pressed").update(scale=10)),
    ("I15", "a channel whose unit has no suffix",
     lambda d: channel(d, "analog", "sample").update(unit="count")),
    ("I15", "a channel without its accessor",
     lambda d: drop(d["reading"]["accessors"], "humidity_rh")),
    ("I15", "an accessor with the wrong suffix", lambda d: pick(
        d["reading"]["accessors"], "pressure_pa").update(name="pressure_mv")),
    ("I15", "an accessor for no channel", lambda d: d["reading"]["accessors"].append(
        {"name": "altitude_pa", "channel": "altitude", "unit": "Pa"})),
    ("I15", "two units with one suffix",
     lambda d: pick(d["units"], "Pa").update(suffix="_c")),
    ("I16", "brightness that is optional",
     lambda d: led_option(d, "brightness_permille").update(required=False)),
    ("I16", "brightness of zero",
     lambda d: led_option(d, "brightness_permille")["range"].update(min=0)),
    ("I16", "brightness with a default", lambda d: led_option(
        d, "brightness_permille").update(default=1000)),
    ("I16", "brightness without a PWM handle", brightness_on_a_gpio_only_device),
    ("I16", "a PWM led without brightness", lambda d: drop(
        pick(d["devices"], "led")["options"], "brightness_permille")),
    ("I16", "a PWM handle no board can refuse",
     lambda d: pick(d["handles"], "pwm_output").update(feature="gpio")),
    ("I17", "an optional clock",
     lambda d: pick(d["system"]["options"], "clock").update(required=False)),
    ("I17", "a clock that cannot sleep", lambda d: d["system"]["clock"].pop()),
    ("I17", "a language with no forever",
     lambda d: d["schedule"]["forever_spelling"].pop()),
    ("I17", "a count that cannot be forever", lambda d: pick(
        pick(d["system"]["methods"], "schedule")["args"], "count").pop("also")),
    ("I17", "a count of zero", lambda d: pick(
        pick(d["system"]["methods"], "every")["args"], "count"
    )["range"].update(min=0)),
    ("I17", "ticks numbered from zero", lambda d: pick(
        d["tick"]["fields"], "number")["range"].update(min=0)),
    ("I18", "zip with a second input", lambda d: operator(d, "zip").update(
        input="reading")),
    ("I18", "latest with one name", lambda d: operator(d, "latest")["args"].pop()),
    ("I18", "a tick into a plain operator",
     lambda d: operator(d, "changes").update(input="tick")),
    ("I18", "map offered to AWK", lambda d: operator(d, "map").pop("not_in")),
    ("I18", "threshold without bounds", lambda d: operator(d, "threshold").pop(
        "bounds")),
    ("I18", "an average of no channel",
     lambda d: operator(d, "moving_average")["args"].pop(0)),
    ("I19", "a driver with no requirements",
     lambda d: d["driver_requirements"]["drivers"].pop()),
    ("I19", "a sensor that asks for pwm", lambda d: d["driver_requirements"][
        "drivers"][0]["features"].append("pwm")),
    ("I19", "a read longer than a bytes value", lambda d: d["driver_requirements"][
        "drivers"][0].update(max_read_bytes=33)),
    ("I19", "led hiding that its feature depends on the handle", lambda d: d[
        "driver_requirements"]["drivers"][3].pop("one_feature_per_handle")),
    ("I20", "a bus the board's table does not narrow",
     lambda d: d["handles"][0]["args"][0].pop("limited_by")),
    ("I20", "an address scan would not probe",
     lambda d: d["handles"][0]["args"][1]["range"].update(max=127)),
    ("I20", "a pull that is assumed", lambda d: pick(
        pick(d["handles"], "gpio_input")["args"], "pull").update(required=False)),
    ("I20", "only pull-up", lambda d: pick(
        pick(d["handles"], "gpio_input")["args"], "pull"
    ).update(range={"values": ["up"]})),
    ("I20", "a transaction that cannot raise its own refusal",
     lambda d: d["bus"]["transaction"]["raises"].remove("not_ready")),
    ("schema", "a channel with no scale",
     lambda d: channel(d, "bme280", "pressure").pop("scale")),
    ("schema", "a channel with no range",
     lambda d: channel(d, "bme280", "pressure").pop("range")),
    ("schema", "a sleeper beside the clock", lambda d: d["system"]["options"].append(
        {"name": "sleeper", "type": "sleeper", "required": True})),
    ("schema", "a duty set from the host",
     lambda d: d["actuator"]["pwm"].update(host_set_duty=True)),
    ("schema", "a second input per operator",
     lambda d: d["operators"].update(inputs_per_operator=2)),
    ("schema", "a misspelled key",
     lambda d: d["devices"][0].update(chanels=[])),
    ("schema", "a missing section", lambda d: d.pop("tick")),
    ("schema", "a wrong type", lambda d: d.update(version=True)),
    ("schema", "an unknown role",
     lambda d: pick(d["devices"], "led").update(role="motor")),
    ("spec", "a missing error", lambda d: drop(d["errors"]["kinds"], "board_unsafe")),
    ("spec", "an invented error", lambda d: d["errors"]["kinds"].append(
        {"name": "oops", "effect": "unknown", "source": "new", "session_kinds": []})),
    ("spec", "a wrong effect", lambda d: pick(
        d["errors"]["kinds"], "busy").update(effect="unknown")),
    ("spec", "a missing operator",
     lambda d: drop(d["operators"]["list"], "changes")),
    ("spec", "a renamed kind", lambda d: (
        d["kinds"].append({"name": "Barometer", "channels": ["pressure"]}))),
    ("spec", "kind channels reordered",
     lambda d: pick(d["kinds"], "Accelerometer")["channels"].reverse()),
    ("spec", "a missing driver", lambda d: drop(d["devices"], "bme280")),
    ("spec", "a missing tick field",
     lambda d: drop(d["tick"]["fields"], "missed")),
    ("spec", "a session kind moved to another error", lambda d: (
        pick(d["errors"]["kinds"], "config")["session_kinds"].remove("bad_hex"),
        pick(d["errors"]["kinds"], "internal")["session_kinds"].append("bad_hex"))),
    ("spec", "humidity at the wrong scale", lambda d: (
        channel(d, "bme280", "humidity").update(scale=100))),
    ("spec", "a channel range moved",
     lambda d: channel(d, "bme280", "temperature")["range"].update(max=12500)),
    ("spec", "a channel the spec does not list", lambda d: (
        pick(d["devices"], "analog")["channels"].pop(),
        drop(d["reading"]["accessors"], "voltage_mv"))),
    ("spec", "an option value the spec does not allow", lambda d: pick(
        pick(d["devices"], "lsm6dsox")["options"], "rate_hz"
    )["range"]["one_of"].append(416)),
    ("spec", "an option range moved", lambda d: pick(
        pick(d["devices"], "analog")["options"], "reference_mv"
    )["range"].update(max=3300)),
    ("spec", "an operator fed something else",
     lambda d: operator(d, "changes").update(input="reading")),
    ("spec", "a missing rule",
     lambda d: drop(d["rules"]["builders"], "blink")),
    ("spec", "a requirement the spec does not list", lambda d: d[
        "driver_requirements"]["drivers"][2]["features"].append("time")),
]  # fmt: skip


class Fixture(unittest.TestCase):
    def test_the_real_fixture_passes(self) -> None:
        self.assertEqual(check_api.check(API, SCHEMA, SPEC), [])


class NegativeControls(unittest.TestCase):
    def test_every_breakage_is_reported_by_its_rule(self) -> None:
        for rule, what, edit in CONTROLS:
            with self.subTest(rule=rule, what=what):
                found = problems_after(edit)
                self.assertTrue(
                    any(p.startswith(rule + ":") for p in found),
                    f"{rule} stayed silent; got {found}",
                )
                self.assertFalse(any("could not run" in p for p in found), found)

    def test_every_invariant_has_a_control(self) -> None:
        self.assertEqual(
            set(check_api.INVARIANTS) - {rule for rule, _, _ in CONTROLS}, set()
        )


class FailsClosed(unittest.TestCase):
    def test_duplicate_key(self) -> None:
        twice = API.replace('"version": 1,', '"version": 1, "version": 1,')
        self.assertIn("duplicate key", check_api.check(twice, SCHEMA, SPEC)[0])

    def test_not_json(self) -> None:
        for text in ("{", '{"a": NaN}'):
            self.assertTrue(check_api.check(text, SCHEMA, SPEC)[0].startswith("json:"))
            self.assertTrue(check_api.check(API, text, SPEC)[0].startswith("json:"))

    def test_unimplemented_schema_keyword(self) -> None:
        # Deep inside a branch the fixture may never reach.
        schema = json.loads(SCHEMA)
        schema["$defs"]["range"]["anyOf"][0]["maxProperties"] = 1
        found = check_api.check(API, json.dumps(schema), SPEC)
        self.assertIn("unsupported keyword 'maxProperties'", found[0])

    def test_open_additional_properties(self) -> None:
        schema = json.loads(SCHEMA)
        schema["additionalProperties"] = True
        found = check_api.check(API, json.dumps(schema), SPEC)
        self.assertIn("may only be false", found[0])

    def test_non_object_subschema(self) -> None:
        self.assertIn("must be an object", check_api.schema_problems(True)[0])

    def test_a_rule_that_crashes_is_a_failure(self) -> None:
        # With the schema gutted, a shapeless document reaches the rules.
        found = check_api.check("{}", "{}", "")
        self.assertIn("I01", check_api.INVARIANTS)
        self.assertTrue(any("could not run" in p for p in found), found)

    def test_an_emptied_spec(self) -> None:
        found = check_api.check(API, SCHEMA, "")
        for what in (
            "error", "operator", "kind", "device", "tick field", "channel",
            "option", "channel unit", "state", "requirement", "operator input",
            "rule",
        ):  # fmt: skip
            self.assertIn(f"spec: cannot find the {what} list", found)

    def test_an_unclosed_tick_sketch(self) -> None:
        self.assertIsNone(check_api.tick_keys("tick = { number,\n"))


class SmallValidator(unittest.TestCase):
    """The schema keywords, one failing value each."""

    def test_keywords(self) -> None:
        for schema, bad in (
            ({"type": "null"}, 0),
            ({"type": "integer"}, True),
            ({"const": 1}, True),
            ({"enum": [1]}, True),
            ({"pattern": "^a$"}, "b"),
            ({"minLength": 1}, ""),
            ({"minimum": 1}, 0),
            ({"minItems": 1}, []),
            ({"items": {"type": "string"}}, [1]),
            ({"required": ["a"]}, {}),
            ({"additionalProperties": False}, {"a": 1}),
            ({"anyOf": [{"type": "string"}]}, 1),
        ):
            with self.subTest(schema=schema):
                self.assertTrue(check_api.validate(bad, schema, schema))


class Main(unittest.TestCase):
    def run_main(self, read_text) -> tuple[int, str]:
        out: list[str] = []
        return check_api.main(read_text, out.append), "".join(out)

    def test_ok(self) -> None:
        status, out = self.run_main(lambda p: p.read_text(encoding="utf-8"))
        self.assertEqual((status, out), (0, "api.json: ok\n"))

    def test_problems_exit_nonzero(self) -> None:
        status, out = self.run_main(lambda p: "{}")
        self.assertEqual(status, 1)
        self.assertIn("problem(s)", out)

    def test_unreadable(self) -> None:
        def missing(path):
            raise FileNotFoundError(path)

        status, out = self.run_main(missing)
        self.assertEqual(status, 1)
        self.assertIn("cannot read", out)


if __name__ == "__main__":
    unittest.main()
