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

API, SCHEMA, SPEC, BVM04H, BVM01 = (
    path.read_text(encoding="utf-8") for path in check_api.PATHS
)


def pick(items: list, name: object, key: str | None = None) -> dict:
    """The entry called ``name`` (by ``name`` or ``id``, or by ``key``)."""
    keys = (key,) if key else ("name", "id")
    return next(i for i in items if name in [i.get(k) for k in keys])


def led_option(doc: dict, name: str) -> dict:
    return pick(pick(doc["devices"], "led")["options"], name)


def problems_after(edit: Callable[[dict], object]) -> list[str]:
    doc = json.loads(API)
    edit(doc)
    return check_api.check(json.dumps(doc), SCHEMA, SPEC, BVM04H, BVM01)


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
    ("I07", "power without the glitch-free open", lambda d: pick(
        d["actuator"]["load_classes"], "power").update(requires_port=None)),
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
     lambda d: d["refusals"][0]["errors"].append("oops")),
    ("I12", "board treated as one session kind", lambda d: pick(
        d["errors"]["kinds"], "board_fault")["session_kinds"].append("board")),
    ("I12", "a board code mapped to no error",
     lambda d: d["errors"]["board_codes"][0].update(kind="oops")),
    ("I12", "an exchange error that does not exist",
     lambda d: d["errors"]["kinds"].remove(pick(d["errors"]["kinds"], "busy"))),
    ("I12", "one session kind with two meanings", lambda d: pick(
        d["errors"]["kinds"], "link")["session_kinds"].append("usage")),
    ("protocol", "a driver kind named like a session kind", rename_driver_kind),
    ("protocol", "a session kind that maps nowhere", lambda d: pick(
        d["errors"]["kinds"], "internal")["session_kinds"].remove("unknown_label")),
    ("protocol", "a session kind BVM04h does not have", lambda d: pick(
        d["errors"]["kinds"], "link")["session_kinds"].append("unplugged")),
    ("protocol", "a board code left out",
     lambda d: d["errors"]["board_codes"].pop()),
    ("protocol", "a board code BVM01 does not have", lambda d: d["errors"][
        "board_codes"].append({"code": 0x0500, "bvm01_name": "Melted",
                               "answer_to": "any", "kind": "board_fault"})),
    ("protocol", "a board code under the wrong name",
     lambda d: d["errors"]["board_codes"][0].update(bvm01_name="BadCrc")),
    ("I12", "internal claiming nothing was sent", lambda d: pick(
        d["errors"]["kinds"], "internal").update(effect="not_sent")),
    ("I12", "internal closing the handles without a reset", lambda d: pick(
        d["errors"]["after"], "internal", "kind").update(sends="nothing")),
    ("I12", "internal resetting but leaving the handles open", lambda d: pick(
        d["errors"]["after"], "internal", "kind").update(handles_then="open")),
    ("I12", "a failed reset after internal meaning nothing", lambda d: pick(
        d["errors"]["after"], "internal", "kind").pop("reset_fails")),
    ("schema", "a failed reset that is not board_unsafe", lambda d: pick(
        d["errors"]["after"], "board_fault", "kind").update(reset_fails="link")),
    ("I12", "nothing said about what follows internal", lambda d: d["errors"][
        "after"].remove(pick(d["errors"]["after"], "internal", "kind"))),
    ("I12", "link sending a reset on a dead link", lambda d: pick(
        d["errors"]["after"], "link", "kind").update(sends="RESET_VM")),
    ("I12", "what follows a kind said twice", lambda d: d["errors"]["after"].append(
        dict(pick(d["errors"]["after"], "link", "kind")))),
    ("I12", "what follows an unknown kind", lambda d: d["errors"]["after"].append(
        {"kind": "oops", "sends": "RESET_VM", "handles_then": "open",
         "reset_fails": "board_unsafe"})),
    ("spec", "board_fault closing the handles", lambda d: pick(
        d["errors"]["after"], "board_fault", "kind").update(handles_then="closed")),
    ("I12", "the reset outcome not reported", lambda d: drop(
        d["errors"]["fields"], "reset")),
    ("I12", "one board code row said twice", lambda d: d["errors"][
        "board_codes"].append(dict(d["errors"]["board_codes"][0]))),
    ("I12", "a specific row that only repeats the any row", lambda d: pick(
        d["errors"]["board_codes"], "run", "answer_to").update(
            code=257, kind="busy", bvm01_name="ResourceBusy")),
    ("spec", "a busy answer to a run treated as an admission refusal",
     lambda d: d["errors"]["board_codes"].remove(next(
         r for r in d["errors"]["board_codes"]
         if r["code"] == 257 and r["answer_to"] == "run"))),
    ("I12", "an answer class missing", lambda d: pick(
        d["errors"]["answers"], "run").update(name="upload")),
    ("I12", "an upload request that any does not cover", lambda d: pick(
        d["errors"]["answers"], "upload")["requests"].append("PROGRAM_ABORT")),
    ("I12", "a request listed twice in a class", lambda d: pick(
        d["errors"]["answers"], "any")["requests"].append("PING")),
    ("I12", "a request that is both an upload and a run", lambda d: pick(
        d["errors"]["answers"], "upload")["requests"].append("RUN")),
    ("protocol", "any leaving out a request", lambda d: pick(
        d["errors"]["answers"], "any")["requests"].remove("READ_STATE")),
    ("protocol", "any naming a frame the board sends", lambda d: pick(
        d["errors"]["answers"], "any")["requests"].append("PONG")),
    ("I12", "a faulted run counted as success", lambda d: pick(
        d["errors"]["run_statuses"], "faulted", "status").update(outcome="ok")),
    ("I12", "a run still running counted as success", lambda d: pick(
        d["errors"]["run_statuses"], "running", "status").update(outcome="ok")),
    ("I12", "no run counted as success", lambda d: pick(
        d["errors"]["run_statuses"], "halted", "status").update(outcome="internal")),
    ("I12", "a refused run without after-fault handling", lambda d: pick(
        d["errors"]["run_statuses"], "faulted", "status").pop("after_fault")),
    ("I12", "a run status mapped to no error", lambda d: pick(
        d["errors"]["run_statuses"], "stopped", "status").update(outcome="oops")),
    ("I12", "two run statuses with one value", lambda d: pick(
        d["errors"]["run_statuses"], "stopped", "status").update(value=1)),
    ("protocol", "a run status left out", lambda d: d["errors"]["run_statuses"].pop()),
    ("protocol", "a run status BVM01 does not have", lambda d: d["errors"][
        "run_statuses"].append({"status": "paused", "value": 5, "outcome": "internal"})),
    ("spec", "a stopped foreground run treated as refused", lambda d: pick(
        d["errors"]["run_statuses"], "stopped", "status").update(
            outcome="board_refused", after_fault=True)),
    ("I12", "raw authority excusing a kind that is not a defect", lambda d: d[
        "errors"]["raw_authority"]["session_kinds"].append("bad_hex")),
    ("I12", "raw authority excusing a code that is never a defect", lambda d: d[
        "errors"]["raw_authority"]["board_codes"].append(0x0400)),
    ("spec", "raw authority excusing fewer kinds than the spec", lambda d: d[
        "errors"]["raw_authority"]["session_kinds"].remove("unknown_op")),
    ("schema", "a user's bad assembly reported as a defect", lambda d: d[
        "errors"]["raw_authority"].update(session_kinds_are="internal")),
    ("I10", "AWK keeping a stale value for not_driven", lambda d: d["actuator"][
        "state"]["awk_value_cleared_for"].remove("not_driven")),
    ("I10", "AWK clearing the value of a driven pin", lambda d: d["actuator"][
        "state"]["awk_value_cleared_for"].append("driven")),
    ("schema", "Lua returning nil where the client raises", lambda d: d["actuator"][
        "state"].update(lua_when_not_open="nil, err")),
    ("schema", "a session verb that reads like READ_STATE", lambda d: d["actuator"][
        "state"].update(session_verb="state")),
    ("spec", "a Lua state call the spec does not have", lambda d: pick(
        d["actuator"]["state"]["access"], "lua", "language").update(
            text="led.state")),
    ("spec", "the latch rule forgetting PWM", lambda d: d["actuator"][
        "latch_before_direction_covers"].remove("pwm.write")),
    ("spec", "the latch rule forgetting ejected code", lambda d: d["actuator"][
        "latch_before_direction_covers"].remove("board-vm-eject")),
    ("I22", "a language with no word on idempotence", lambda d: d["system"]["retry"][
        "idempotent_declaration"]["spelling"].pop()),
    ("spec", "an idempotent spelling the spec does not have", lambda d: pick(
        d["system"]["retry"]["idempotent_declaration"]["spelling"], "ruby",
        "language").update(text="idempotent!")),
    ("schema", "a driver retried unless it says otherwise", lambda d: d["system"][
        "retry"]["idempotent_declaration"].update(omitted_means=True)),
    ("schema", "the tick cap reported as a bad option", lambda d: d["schedule"].update(
        number_exhausted="config")),
    ("spec", "a schedule that cannot say it ran out of numbers", lambda d: pick(
        d["system"]["methods"], "schedule")["raises"].remove("schedule_exhausted")),
    ("spec", "forever spelled another way in Ruby", lambda d: pick(
        d["schedule"]["forever_spelling"], "ruby", "language").update(
            text="count: Float::INFINITY")),
    ("spec", "a floor division that truncates", lambda d: pick(
        d["reading"]["floor_division"], "elixir", "language").update(
            text="div(a, b)")),
    ("schema", "a Lua too old to floor-divide", lambda d: d["reading"].update(
        lua_needs="5.1")),
    ("spec", "an on duty computed another way", lambda d: d["actuator"]["pwm"].update(
        on_duty="round(brightness_permille × 65535 / 1000)")),
    ("spec", "an active-low duty that is not inverted", lambda d: d["actuator"][
        "pwm"].update(active_low="duty")),
    ("spec", "a Reading without its raw bytes", lambda d: drop(
        d["reading"]["fields"], "raw")),
    ("spec", "a Reading method the spec does not have", lambda d: d["reading"][
        "methods"].append({**d["reading"]["methods"][0], "name": "decimal"})),
    ("spec", "bme280 no longer a Thermometer", lambda d: pick(
        d["devices"], "bme280").update(kinds=[])),
    ("spec", "the die temperature passed off as a Thermometer", lambda d: pick(
        d["devices"], "lsm6dsox")["kinds"].append("Thermometer")),
    ("spec", "the LED given a kind", lambda d: pick(
        d["devices"], "led")["kinds"].append("Switch")),
    ("schema", "safe on allowed with a power load", lambda d: d["actuator"][
        "safe"].update(on_requires_load="power")),
    ("spec", "the die temperature no longer excluded", lambda d: pick(
        d["devices"], "lsm6dsox").pop("not_kinds")),
    ("spec", "an exclusion the spec does not make", lambda d: pick(
        d["devices"], "button").update(not_kinds=["Thermometer"])),
    ("I11", "a device excluded from a kind it has", lambda d: pick(
        d["devices"], "lsm6dsox").update(not_kinds=["Accelerometer"])),
    ("I11", "a device excluded from a kind nobody has", lambda d: pick(
        d["devices"], "lsm6dsox").update(not_kinds=["Barometer"])),
    ("schema", "a truthy non-boolean accepted as idempotent", lambda d: d["system"][
        "retry"]["idempotent_declaration"].update(not_a_boolean="closed")),
    ("schema", "a subclass inheriting a declaration for a read it replaced",
     lambda d: d["system"]["retry"]["idempotent_declaration"].update(
         inherited_when_read_is_overridden=True)),
    ("schema", "a nil idempotent in Lua treated as a bad value", lambda d: d["system"][
        "retry"]["idempotent_declaration"].update(lua_nil_is="config")),
    ("schema", "an absent idempotent treated as declared", lambda d: d["system"][
        "retry"]["idempotent_declaration"].update(absent_means="declared")),
    ("schema", "idempotent not covering a partial read", lambda d: d["system"][
        "retry"]["idempotent_declaration"].update(covers_partial_read=False)),
    ("schema", "the packages not testing a truthy non-boolean", lambda d: d["system"][
        "retry"]["idempotent_declaration"]["packages_test"].pop(0)),
    ("schema", "a retried error that does not exist",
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
    ("spec", "an override the spec does not have", lambda d: d["errors"][
        "board_codes"].append({"code": 1, "bvm01_name": "InvalidFrame",
                               "answer_to": "run", "kind": "internal"})),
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
    ("I21", "an optional device option", lambda d: pick(
        pick(d["devices"], "lsm6dsox")["options"], "rate_hz").update(required=False)),
    ("I21", "a device option with a default", lambda d: pick(
        pick(d["devices"], "lsm6dsox")["options"], "rate_hz").update(default=104)),
    ("I22", "an operation that does not say whether it exchanges",
     lambda d: pick(d["devices"], "bme280")["methods"][0].pop("exchanges")),
    ("I22", "the exchange set repeated", lambda d: pick(
        pick(d["devices"], "led")["methods"], "set")["raises"].append("link")),
    ("I22", "an actuator close that cannot fail", lambda d: pick(
        pick(d["devices"], "led")["methods"], "close").update(exchanges=False)),
    ("I22", "a sensor close that talks to the board", lambda d: pick(
        pick(d["devices"], "button")["methods"], "close").update(exchanges=True)),
    ("I22", "a read that exchanges nothing", lambda d: pick(
        pick(d["devices"], "analog")["methods"], "read").update(exchanges=False)),
    ("I22", "a retried kind no read raises", lambda d: [
        method["raises"].remove("not_ready")
        for device in d["devices"]
        for method in device["methods"]
        if method["name"] == "read" and "not_ready" in method["raises"]]),
    ("I24", "a code for any request outside the exchange set", lambda d: next(
        row for row in d["errors"]["board_codes"] if row["answer_to"] == "any"
    ).update(kind="closed")),
    ("I23", "an argument that became optional", lambda d: pick(
        operator(d, "moving_average")["args"], "n").update(required=False)),
    ("I23", "a retry that must be given", lambda d: pick(
        pick(d["system"]["methods"], "add")["args"], "retry").update(required=True)),
    ("schema", "background deploy called supported",
     lambda d: pick(d["rules"]["modes"], "background").update(supported=True)),
    ("schema", "safe on with a power load allowed",
     lambda d: d["actuator"]["safe"].update(on_with_power="busy")),
    ("schema", "a retried set that grew",
     lambda d: d["system"]["retry"]["retried"].append("config_lost")),
    ("schema", "a refusal with another error",
     lambda d: d["schedule"].update(actuator_scheduled="busy")),
    ("schema", "a clock time past 2^53",
     lambda d: d["reading"]["time_range"].update(max=2**53)),
    ("schema", "a non-idempotent read retried",
     lambda d: d["system"]["retry"].update(read_must_be_idempotent=False)),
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
    ("spec", "a longer read than the spec gives", lambda d: d[
        "driver_requirements"]["drivers"][0].update(max_read_bytes=27)),
    ("spec", "an option required on another condition", lambda d: pick(
        pick(d["devices"], "analog")["options"], "reference_mv").update(required=True)),
    ("spec", "an option in another unit", lambda d: (
        pick(pick(d["devices"], "led")["options"], "active").update(unit="count"))),
    ("spec", "more poll tries than the spec allows", lambda d: d["bus"][
        "transaction"]["steps"][2]["args"][3]["range"].update(max=200)),
    ("spec", "a longer write", lambda d: d["bus"]["transaction"]["steps"][0][
        "args"][0]["length"].update(max=64)),
    ("spec", "a longer period", lambda d: pick(
        pick(d["system"]["methods"], "every")["args"], "period_ms"
    )["range"].update(max=86400001)),
    ("spec", "schedule and every disagreeing", lambda d: pick(
        pick(d["system"]["methods"], "schedule")["args"], "periods"
    )["range"].update(min=10)),
    ("spec", "a sixth retry", lambda d: pick(
        d["system"]["retry"]["fields"], "count")["range"].update(max=6)),
    ("spec", "a backoff as long as the total", lambda d: pick(
        d["system"]["retry"]["fields"], "backoff_ms")["range"].update(max=10000)),
    ("spec", "a wider moving average", lambda d: pick(
        operator(d, "moving_average")["args"], "n")["range"].update(max=65)),
    ("spec", "a bus number past a byte",
     lambda d: d["handles"][0]["args"][0]["range"].update(max=256)),
    ("spec", "another clock check default", lambda d: pick(
        d["system"]["options"], "clock_check_ms").update(default=5000)),
    ("spec", "an own kind dropped", lambda d: pick(
        pick(d["devices"], "bme280")["methods"], "open")["raises"].remove(
            "calibration")),
    ("spec", "a board code given another meaning", lambda d: pick(
        d["errors"]["board_codes"], 0x0101, "code").update(kind="board_fault")),
    ("schema", "another board code default",
     lambda d: d["errors"].update(board_code_default="link")),
    ("spec", "a refusal with another error",
     lambda d: d["refusals"][0].update(errors=["closed"])),
    ("spec", "a refusal dropped", lambda d: d["refusals"].pop()),
    ("spec", "an error field renamed",
     lambda d: pick(d["errors"]["fields"], "step").update(name="stage")),
    ("spec", "the I2C bound decided without the owner", lambda d: (
        d["bus"]["transaction"].update(i2c_operation_bound_ms=30),
        d["open_items"].clear())),
    ("spec", "another proposed I2C bound", lambda d: d["bus"]["transaction"][
        "i2c_operation_bound_ms"].update(proposed=25)),
]  # fmt: skip


class Fixture(unittest.TestCase):
    def test_the_real_fixture_passes(self) -> None:
        self.assertEqual(check_api.check(API, SCHEMA, SPEC, BVM04H, BVM01), [])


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


def leaves(value: object, path: tuple = ()) -> list[tuple[tuple, object]]:
    """Every scalar in the document, with the keys and indexes that reach it."""
    if isinstance(value, dict):
        return [x for k, v in value.items() for x in leaves(v, (*path, k))]
    if isinstance(value, list):
        return [x for i, v in enumerate(value) for x in leaves(v, (*path, i))]
    return [(path, value)]


def with_leaf(path: tuple, new: object) -> list[str]:
    doc = json.loads(API)
    holder = doc
    for step in path[:-1]:
        holder = holder[step]
    holder[path[-1]] = new
    return check_api.check(json.dumps(doc), SCHEMA, SPEC, BVM04H, BVM01)


class EverySettledValueIsHeld(unittest.TestCase):
    """A sweep: nudge each value, one at a time, and something must object.

    The controls above are chosen by hand, so they cover what someone thought
    of.  This covers the rest mechanically.  Every number in the contract is
    moved by one, every true/false is flipped, and every error a refusal names
    is swapped for another real error.  If the checker stays silent, that
    value is not tied to the spec, the schema or a rule, and could drift.
    """

    def survivors(self, wanted: type, change) -> list[str]:
        alive = []
        for path, value in leaves(json.loads(API)):
            if type(value) is wanted and not with_leaf(path, change(value)):
                alive.append(".".join(map(str, path)))
        return alive

    def test_every_integer(self) -> None:
        self.assertEqual(self.survivors(int, lambda n: n + 1), [])

    def test_every_boolean(self) -> None:
        self.assertEqual(self.survivors(bool, lambda b: not b), [])

    def test_every_error_reference(self) -> None:
        alive = []
        lists = check_api.ERROR_LISTS
        for path, value in leaves(json.loads(API)):
            named = path[-1] in check_api.ERROR_REFS or (
                len(path) > 1 and path[-2] in lists
            )
            if path[0] == "errors" and path[1] == "kinds":
                continue  # the kinds' own names and effects: the spec table
            swap = "board_reset" if value != "board_reset" else "busy"
            if named and isinstance(value, str) and not with_leaf(path, swap):
                alive.append(".".join(map(str, path)))
        self.assertEqual(alive, [])


class FailsClosed(unittest.TestCase):
    def check(self, api: str = API, schema: str = SCHEMA) -> list[str]:
        return check_api.check(api, schema, SPEC, BVM04H, BVM01)

    def test_duplicate_key(self) -> None:
        twice = API.replace('"version": 1,', '"version": 1, "version": 1,')
        self.assertIn(
            "duplicate key", check_api.check(twice, SCHEMA, SPEC, BVM04H, BVM01)[0]
        )

    def test_not_json(self) -> None:
        for text in ("{", '{"a": NaN}'):
            for found in (
                check_api.check(text, SCHEMA, SPEC, BVM04H, BVM01),
                check_api.check(API, text, SPEC, BVM04H, BVM01),
            ):
                self.assertTrue(found[0].startswith("json:"))

    def test_a_number_too_large_to_hold(self) -> None:
        # 1e999 is valid JSON; Python would read it as infinity.
        for text in ("1e999", "-1e999", "1.5e400"):
            with self.subTest(text):
                self.assertRaises(ValueError, check_api.load_json, text)
                edited = API.replace('"version": 1,', f'"version": {text},', 1)
                self.assertNotEqual(edited, API)
                self.assertIn("json: api.json", self.check(edited)[0])
        self.assertEqual(check_api.load_json("1.5e3"), 1500.0)

    def test_nesting_too_deep_to_read(self) -> None:
        deep = "[" * 100_000 + "]" * 100_000
        self.assertRaises(ValueError, check_api.load_json, deep)
        self.assertIn("json: api.json", self.check(deep)[0])
        self.assertIn("json: api.schema.json", self.check(API, deep)[0])

    def test_the_depth_limit_is_exact_and_ignores_strings(self) -> None:
        limit = check_api.MAX_DEPTH
        check_api.load_json("[" * limit + "]" * limit)
        self.assertRaises(
            ValueError,
            check_api.load_json,
            "[" * (limit + 1) + "]" * (limit + 1),
        )
        # Brackets in a string, escaped quotes and backslashes included, and
        # siblings do not count.
        text = '["\\"' + "[{" * limit + '", "\\\\", ' + "[], " * limit + "[]]"
        self.assertEqual(len(check_api.load_json(text)), limit + 3)

    def test_nesting_too_deep_to_check(self) -> None:
        # Shallow enough to parse, deep enough to exhaust the walk that
        # follows: the validator uses two calls for each level of this
        # schema (the reference, then the items).  Where each line falls
        # depends on the interpreter, so a range of depths is tried: each must
        # be a "no" and never a crash, and both refusals must be seen.
        schema = (
            '{"$defs": {"n": {"type": "array", "items": {"$ref": "#/$defs/n"}}},'
            ' "$ref": "#/$defs/n"}'
        )
        said = set()
        for depth in range(400, 1500, 100):
            problems = self.check("[" * depth + "]" * depth, schema)
            said.add(problems[0])
        self.assertIn("schema: nested too deeply to check", said)
        self.assertIn("json: api.json: nested too deeply to read", said)

    def test_unimplemented_schema_keyword(self) -> None:
        # Deep inside a branch the fixture may never reach.
        schema = json.loads(SCHEMA)
        schema["$defs"]["range"]["anyOf"][0]["maxProperties"] = 1
        found = check_api.check(API, json.dumps(schema), SPEC, BVM04H, BVM01)
        self.assertIn("unsupported keyword 'maxProperties'", found[0])

    def test_open_additional_properties(self) -> None:
        schema = json.loads(SCHEMA)
        schema["additionalProperties"] = True
        found = check_api.check(API, json.dumps(schema), SPEC, BVM04H, BVM01)
        self.assertIn("may only be false", found[0])

    def test_non_object_subschema(self) -> None:
        self.assertIn("must be an object", check_api.schema_problems(True)[0])

    def test_a_rule_that_crashes_is_a_failure(self) -> None:
        # With the schema gutted, a shapeless document reaches the rules.
        found = check_api.check("{}", "{}", "", "", "")
        self.assertIn("I01", check_api.INVARIANTS)
        self.assertTrue(any("could not run" in p for p in found), found)

    def test_an_emptied_spec(self) -> None:
        found = check_api.check(API, SCHEMA, "", BVM04H, BVM01)
        for what in (
            "error", "operator", "kind", "device", "tick field", "channel",
            "option", "channel unit", "state", "requirement", "operator input",
            "rule", "bus limit", "schedule limit", "limit", "operation",
            "board code", "refusal", "error field",
        ):  # fmt: skip
            self.assertIn(f"spec: cannot find the {what} list", found)
        self.assertIn(
            "spec: open question 15 (the I2C bound) must appear exactly once, not 0 times",
            found,
        )

    def test_an_emptied_session_spec(self) -> None:
        found = check_api.check(API, SCHEMA, SPEC, "", BVM01)
        self.assertEqual(found, ["protocol: cannot find the session kinds in BVM04h"])

    def test_an_emptied_protocol_spec(self) -> None:
        found = check_api.check(API, SCHEMA, SPEC, BVM04H, "")
        self.assertEqual(found, ["protocol: cannot find the error codes in BVM01"])

    def test_a_protocol_spec_missing_one_table(self) -> None:
        for header, said in (
            ("| Type | Name | Direction | Payload |", "the message types"),
            ("| Value | Name | Meaning |", "the run statuses"),
        ):
            with self.subTest(header):
                self.assertIn(header, BVM01)
                edited = BVM01.replace(header, "| moved |")
                found = check_api.check(API, SCHEMA, SPEC, BVM04H, edited)
                self.assertEqual(found, [f"protocol: cannot find {said} in BVM01"])

    def test_a_new_request_or_run_status_fails_until_it_is_mapped(self) -> None:
        for row in (
            "| `0x0B` | `RESET_VM` | host -> board | empty |",
            "| `0x04` | `faulted` | Program halted with an error |",
        ):
            with self.subTest(row):
                self.assertIn(row, BVM01)
                added = row.replace("RESET_VM", "ERASE").replace("faulted", "melted")
                edited = BVM01.replace(row, row + "\n" + added)
                found = check_api.check(API, SCHEMA, SPEC, BVM04H, edited)
                self.assertTrue(found and found[0].startswith("protocol:"), found)

    def test_a_new_session_kind_or_board_code_fails_until_it_is_mapped(self) -> None:
        more = BVM04H.replace("| `usage` |", "| `usage`, `unplugged` |")
        found = check_api.check(API, SCHEMA, SPEC, more, BVM01)
        self.assertEqual(found, ["protocol: session kind 'unplugged' maps to no kind"])
        more = BVM01.replace("| `0x0400` |", "| `0x0500` | `Melted` |\n| `0x0400` |")
        found = check_api.check(API, SCHEMA, SPEC, BVM04H, more)
        self.assertEqual(found, ["protocol: board code 0x0500 (Melted) is not mapped"])

    def test_every_live_control_code_and_kind_is_held_by_both_documents(self) -> None:
        """BVM27's codes and BVM04h's new kinds: each mapping is pinned twice.

        Drop a row from the fixture and BVM01 or BVM04h objects (the protocol
        has a code or kind with no meaning here).  Give it another kind and
        BVM26's own table objects.  Neither document alone would notice both.
        """
        codes = {
            0x0006: "busy", 0x0007: "board_reset", 0x0008: "board_reset",
            0x0210: "internal", 0x0211: "busy", 0x0212: "board_reset",
            0x0213: "link", 0x0214: "internal", 0x0215: "link",
            0x0216: "internal", 0x0217: "link", 0x0218: "board_reset",
            0x0219: "busy", 0x021A: "busy", 0x0221: "internal",
        }  # fmt: skip
        for code, kind in codes.items():
            with self.subTest(code=hex(code)):
                row = pick(json.loads(API)["errors"]["board_codes"], code, "code")
                self.assertEqual(row["kind"], kind)

                def remove_row(d: dict, code: int = code) -> None:
                    rows = d["errors"]["board_codes"]
                    rows.remove(pick(rows, code, "code"))

                found = problems_after(remove_row)
                self.assertTrue(
                    any(
                        p.startswith(f"protocol: board code {code:#06x}") for p in found
                    ),
                    found,
                )
                other = "board_fault" if kind != "board_fault" else "link"
                found = problems_after(
                    lambda d, code=code, other=other: pick(
                        d["errors"]["board_codes"], code, "code"
                    ).update(kind=other)
                )
                self.assertTrue(
                    any(p.startswith("spec: board code") for p in found), found
                )
        kinds = {
            "reset_detected": "board_reset", "session_lost": "board_reset",
            "unresponsive": "link", "run_in_progress": "busy",
            "raw_authority": "config",
        }  # fmt: skip
        for session, kind in kinds.items():
            with self.subTest(session=session):
                owner = pick(json.loads(API)["errors"]["kinds"], kind)
                self.assertIn(session, owner["session_kinds"])
                found = problems_after(
                    lambda d, session=session, kind=kind: pick(
                        d["errors"]["kinds"], kind
                    )["session_kinds"].remove(session)
                )
                self.assertIn(
                    f"protocol: session kind {session!r} maps to no kind", found
                )
                self.assertIn(session, BVM04H)
        for request in ("BOOTLOADER_REBOOT", "RUN_STATUS", "PROGRAM_DROP"):
            with self.subTest(request=request):
                found = problems_after(
                    lambda d, request=request: pick(d["errors"]["answers"], "any")[
                        "requests"
                    ].remove(request)
                )
                self.assertIn(
                    f"protocol: request {request} and the any class disagree", found
                )

    def test_a_reworded_spec_is_noticed(self) -> None:
        # The comparisons with prose must fail when the prose changes, in
        # either direction: these edit the spec, not the fixture.
        for old, new in (
            (
                "`malformed_reading` and `reading_out_of_range` (open question 19)",
                "`malformed_reading`, `reading_out_of_range` and `link` (open question 19)",
            ),
            (
                "`board_reset`, `board_unsafe`, `link`, `internal`. They are not repeated",
                "`board_unsafe`, `link`. They are not repeated",
            ),
            (
                "`bme280` is a `Thermometer`, `lsm6dsox` an `Accelerometer`",
                "`bme280` is a `Thermometer`, `lsm6dsox` a `Thermometer`",
            ),
            ('allowed **only with `load="indicator"`**', "allowed with any load"),
            ("| Lua | `a // b` |", "| Lua | `math.floor(a / b)` |"),
            ("Ruby `count: :forever`,", "Ruby `count: nil`,"),
            (
                "duty `floor(brightness_permille × 65535 / 1000)`",
                "duty `brightness_permille × 65`",
            ),
            ("Both use\nthe session verb `output_state`", "Both use\nthe verb `state`"),
            (
                "| `internal` | `RESET_VM`, once, best effort | `closed` |",
                "| `internal` | `nothing` | `closed` |",
            ),
            ("**Lua 5.3 or later**", "**Lua 5.1 or later**"),
            (
                "| `raw` | the bytes the board returned",
                "| `bytes` | the bytes the board returned",
            ),
        ):
            with self.subTest(old=old):
                edited = SPEC.replace(old, new)
                self.assertNotEqual(edited, SPEC, "the spec no longer has this text")
                found = check_api.check(API, SCHEMA, edited, BVM04H, BVM01)
                self.assertTrue(any(p.startswith("spec:") for p in found), found)
                self.assertFalse(any("could not run" in p for p in found), found)

    def spec_problems_after(self, edit: Callable[[str], str]) -> list[str]:
        edited = edit(SPEC)
        self.assertNotEqual(edited, SPEC, "the edit changed nothing")
        found = check_api.check(API, SCHEMA, edited, BVM04H, BVM01)
        self.assertFalse(any("could not run" in p for p in found), found)
        return found

    def test_a_decoy_cannot_stand_in_for_a_changed_sentence(self) -> None:
        # Each lookup reads prose.  Here the real sentence is changed and an
        # unchanged copy is planted where a first-match search would find it:
        # before the original, inside the section that owns it.
        def planted(heading: str, old: str, new: str) -> Callable[[str], str]:
            def edit(spec: str) -> str:
                self.assertEqual(spec.count(old), 1, old)
                changed = spec.replace(old, new)
                return changed.replace(heading + "\n", f"{heading}\n\n{old}\n", 1)

            return edit

        retried = (
            "second read can cure is retried: `board_refused`, `not_ready`,\n"
            "`malformed_reading` and `reading_out_of_range` (open question 19)"
        )
        exchange = (
            "raise any of the exchange set:\n"
            "`busy`, `unsupported_board`, `board_feature_disagreement`, `board_fault`,\n"
            "`board_reset`, `board_unsafe`, `link`, `internal`. They are not repeated"
        )
        kinds = (
            "`bme280` is a `Thermometer`, `lsm6dsox` an `Accelerometer`, `button` a\n"
            "`Switch`. **`lsm6dsox` is not a `Thermometer`**"
        )
        question = SPEC[SPEC.index("15. **The I²C operation bound.**") :]
        question = question[: question.index("16. **")]
        self.assertIn("plans **30 ms**", question)
        for what, edit in (
            ("retried", planted("### Composition", retried,
                                retried.replace("`not_ready`,", "`not_ready`, `link`,"))),
            ("exchange", planted("#### What an operation may raise", exchange,
                                 exchange.replace("`link`, ", ""))),
            ("kinds", planted("### Device, reading and kinds", kinds,
                              kinds.replace("an `Accelerometer`", "a `Thermometer`"))),
            ("question 15", planted("## Open questions for the owner", question,
                                    question.replace("plans **30 ms**", "plans **90 ms**"))),
            ("question 15, two figures", lambda spec: spec.replace(
                "plans **30 ms**", "plans **30 ms** (some say plans **90 ms**)")),
        ):  # fmt: skip
            with self.subTest(what):
                found = self.spec_problems_after(edit)
                self.assertTrue(
                    any("exactly once, not 2 times" in p for p in found), found
                )

    def test_a_sentence_counts_only_in_its_own_section(self) -> None:
        # The sentence is changed where it belongs and left, word for word,
        # somewhere else.  Presence anywhere must not be enough.
        for old in (
            "Both use\nthe session verb `output_state`",
            "When the LED is not open each **raises**",
            "verbs `device`, `read`, `set`, `output_state`,",
            "**AWK has no declaration**",
            "**Only the boolean `true` declares it.**",
            "**Any other value is `config`**",
            "**includes a re-run after a partial read**",
            "**An absent field is undeclared**",
            "in\n  Lua that includes a field set to `nil`",
            "**A driver that overrides `read` does not inherit the declaration.**",
            "library **first sends one best-effort `RESET_VM`**",
            "**Lua 5.3 or later**",
            'allowed **only with `load="indicator"`**',
            'With `load="power"` it is\n`config`',
            "overrides the `any` row of the same code",
            "**Anything else is `board_fault`**",
        ):
            with self.subTest(old=old):
                self.assertEqual(SPEC.count(old), 1)
                elsewhere = f"\n\n## Appendix\n\nIt used to say: {old}.\n"
                found = self.spec_problems_after(
                    lambda spec, old=old, more=elsewhere: (
                        spec.replace(old, "(reworded)") + more
                    )
                )
                self.assertTrue(any("exactly once, not 0" in p for p in found), found)
                found = self.spec_problems_after(
                    lambda spec, old=old: spec.replace(old, f"{old} ({old})")
                )
                self.assertTrue(any("exactly once, not 2" in p for p in found), found)

    def test_what_the_packages_must_test_about_idempotent(self) -> None:
        for old, new in (
            ('tests the values `"false"` and `0`', 'tests the values `"no"` and `0`'),
            ("Each language package tests the values", "A package may test the values"),
        ):
            with self.subTest(new):
                found = self.spec_problems_after(
                    lambda spec, a=old, b=new: spec.replace(a, b)
                )
                self.assertTrue(any(p.startswith("spec:") for p in found), found)

    def test_a_section_that_is_gone_or_doubled(self) -> None:
        for heading in ("#### PWM LEDs", "## Open questions for the owner"):
            for new in ("#### Elsewhere", f"{heading}\n\ntext\n\n{heading}"):
                with self.subTest(heading=heading, new=new):
                    found = self.spec_problems_after(
                        lambda spec, a=heading, b=new: spec.replace(a + "\n", b + "\n")
                    )
                    self.assertTrue(
                        any("must appear exactly once" in p for p in found), found
                    )

    def test_what_a_device_must_not_be_cannot_be_dropped(self) -> None:
        for new in ("`lsm6dsox` also measures temperature", "**`lsm6dsox` differs**"):
            with self.subTest(new):
                found = self.spec_problems_after(
                    lambda spec, new=new: spec.replace(
                        "**`lsm6dsox` is not a `Thermometer`**", new
                    )
                )
                self.assertTrue(any(p.startswith("spec:") for p in found), found)

    def test_fenced_text_is_not_the_spec(self) -> None:
        spec = "## A\n\none\n\n```sh\n# not a heading\n```\n\ntwo\n\n## B\n\nthree\n"
        self.assertEqual(check_api.section(spec, "## A"), "one two")
        self.assertEqual(check_api.section(spec, "## B"), "three")
        self.assertIsNone(check_api.section(spec, "## C"))
        self.assertIsNone(check_api.section(spec + "\n## A\n", "## A"))
        deeper = "## A\n\none\n\n### A1\n\ntwo\n\n## B\n"
        self.assertEqual(check_api.section(deeper, "## A"), "one ### A1 two")
        for text, seen in (
            ("a\n```\nb\n```\nc", ["a", "", "", "", "c"]),
            ("a\n```text\nb\n```\nc", ["a", "", "", "", "c"]),
            ("a\n~~~\nb\n~~~\nd", ["a", "", "", "", "d"]),
            ("a\n````\nb\n````\nd", ["a", "", "", "", "d"]),
            ("   ```\nb\n   ```\nc", ["", "", "", "c"]),
            ("a\n```\nb", ["a", "", ""]),
            # A code span that starts a line is not a fence, and is refused
            # (below); it must at least not swallow what follows it.
            ("```x``` is a span\nb", ["```x``` is a span", "b"]),
        ):
            with self.subTest(text):
                self.assertEqual(check_api.visible(text), seen)

    def test_what_the_checker_will_not_read(self) -> None:
        for text, complaints in (
            ("fine\n\n```text\ncode -->\n```\n\n- a\n  b\n", []),
            ("a <!-- b --> c", ["line 1: an HTML comment"]),
            ("a `<!--` b", ["line 1: an HTML comment"]),
            ("a --> b", ["line 1: an HTML comment"]),
            ("```\n<!--\n```", ["line 2: an HTML comment"]),
            ("a\n\n[//]: # (hidden)", ["line 3: a link-reference definition"]),
            ("[comment]: <> (hidden)", ["line 1: a link-reference definition"]),
            ("  [//]: # 'hidden'", ["line 1: a link-reference definition"]),
            ("```x``` is a span", ["line 1: not a well-formed fence line"]),
            ("``` two words", ["line 1: not a well-formed fence line"]),
            ("~~~ a`b", ["line 1: not a well-formed fence line"]),
            ("a\n    ```\nb", ["line 2: not a well-formed fence line"]),
            ("```\na\n``` text\n```", ["line 3: not a well-formed fence line"]),
            ("```\na\n```sh\n```",
             ["line 3: a fence line inside a fence that does not close it"]),
            ("````\na\n```\n````",
             ["line 3: a fence line inside a fence that does not close it"]),
            ("```\na\n~~~\n```",
             ["line 3: a fence line inside a fence that does not close it"]),
            ("a\n```\nb", ["line 3: a code fence is never closed"]),
            ("a\n\n    code", ["line 3: an indented code block"]),
            ("    code first", ["line 1: an indented code block"]),
            ("a\n\n\tcode", ["line 3: an indented code block"]),
            ("- a\n\n    more of a", ["line 3: an indented code block"]),
            ("a\n    wrapped line", []),
            ("```\n\n    in a fence\n```", []),
            ("```\na\n```\n    after a fence", ["line 4: an indented code block"]),
            ("# Title\n    after a heading", ["line 2: an indented code block"]),
            ("[label]: https://example.test", ["line 1: a link-reference definition"]),
            ("see [label]: not at the margin", []),
            ("<pre>", ["line 1: a line of HTML"]),
            ("   <div hidden>", ["line 1: a line of HTML"]),
            ("<?x", ["line 1: a line of HTML"]),
            ("<![CDATA[", ["line 1: a line of HTML"]),
            ("a < b and `<pre>` in a sentence", []),
            ("```\n<pre>\n```", []),
            ("- ```\n  x", ["line 1: a code fence after a list or quote marker"]),
            ("> ~~~", ["line 1: a code fence after a list or quote marker"]),
            ("1. ```", ["line 1: a code fence after a list or quote marker"]),
            ("  - > ```sh", ["line 1: a code fence after a list or quote marker"]),
            ("- a list item with ``` later", []),
            ("Title\n=====", ["line 2: a setext heading underline or bare rule"]),
            ("Title\n---", ["line 2: a setext heading underline or bare rule"]),
            ("| a |\n| --- |\n| b |", []),
            ("```\n---\n```", []),
            (" ## A", ["line 1: an indented heading"]),
            ("   # A", ["line 1: an indented heading"]),
            ("##\tA", ["line 1: a heading marker followed by a tab"]),
            ("## A\n\ntext", []),
            ("a\x0cb", ["line 1: the character U+000C"]),
            ("a\nb\u2028c", ["line 2: the character U+2028"]),
            ("a\u2029b", ["line 1: the character U+2029"]),
            ("a\x85b", ["line 1: the character U+0085"]),
            ("a\x0bb", ["line 1: the character U+000B"]),
            ("a\x00b", ["line 1: the character U+0000"]),
            ("a\rb", ["line 1: the character U+000D"]),
            ("```\na\x0cb\n```", ["line 2: the character U+000C"]),
            ("a\r\nb\tc\r\n", []),
        ):  # fmt: skip
            with self.subTest(text):
                self.assertEqual(check_api.unreadable(text), complaints)

    def test_a_spec_the_checker_cannot_read_is_refused_not_compared(self) -> None:
        texts = {"BVM26": SPEC, "BVM04h": BVM04H, "BVM01": BVM01}
        for name, rule in (
            ("BVM26", "spec"),
            ("BVM04h", "protocol"),
            ("BVM01", "protocol"),
        ):
            for extra, what in (
                ("A note <!-- hidden --> here.", "an HTML comment"),
                ("Write `<!--` to open.", "an HTML comment"),
                ("And `-->` to close.", "an HTML comment"),
                ("[//]: # (note)", "a link-reference definition"),
                ("```text``` marks a block.", "not a well-formed fence line"),
                ("~~~", "a code fence is never closed"),
                ("    indented", "an indented code block"),
                ("<div hidden>", "a line of HTML"),
                ("- ```", "a code fence after a list or quote marker"),
                ("x\u2028y", "the character U+2028"),
                ("x\x0cy", "the character U+000C"),
                ("Title\n=====", "a setext heading underline or bare rule"),
                (" ## Indented", "an indented heading"),
                ("##\tTabbed", "a heading marker followed by a tab"),
                ("[label]: https://example.test", "a link-reference definition"),
            ):
                with self.subTest(name=name, extra=extra):
                    edited = dict(texts, **{name: texts[name] + "\n\n" + extra + "\n"})
                    found = check_api.check(API, SCHEMA, *edited.values())
                    self.assertTrue(found)
                    for problem in found:
                        self.assertTrue(
                            problem.startswith(f"{rule}: {name} line "), found
                        )
                        self.assertTrue(
                            problem.endswith(f"{what} is not allowed"), found
                        )

    def test_lines_are_split_only_at_line_feeds(self) -> None:
        text = "a\x0cb\u2028c\x85d\r\ne\n"
        self.assertEqual(check_api.lines_of(text), ["a\x0cb\u2028c\x85d", "e", ""])
        # A fence "closer" after a form feed is not a line, so it closes
        # nothing: the heading after it stays hidden.
        hidden = check_api.visible("```\nx\x0c```\n## A\n```")
        self.assertEqual(hidden, ["", "", "", ""])

    def test_a_hidden_copy_cannot_answer_for_a_renamed_section(self) -> None:
        # The real heading is renamed and its checked sentence changed, and
        # the old heading with the old text is planted where it is not prose.
        # In a fence it is not read.  The other hiding places are refused.
        heading = "#### PWM LEDs"
        old = 'allowed **only with `load="indicator"`**'
        body = SPEC[SPEC.index(heading) : SPEC.index("#### After a fault")]
        self.assertIn(old, body)
        gone = f"spec: the section {heading!r} must appear exactly once"
        for what, before, after, said in (
            ("backtick fence", "```text\n", "```\n", gone),
            ("tilde fence", "~~~\n", "~~~\n", gone),
            ("indented fence", "   ```\n", "   ```\n", gone),
            ("html comment", "<!--\n", "-->\n", "an HTML comment is not allowed"),
            ("fence after a code span that looks like one",
             "```text``` is how a block is marked.\n\n```\n", "```\n",
             "not a well-formed fence line is not allowed"),
            ("long fence holding a short one", "````\n```\n", "```\n````\n",
             "a fence line inside a fence that does not close it is not allowed"),
        ):  # fmt: skip
            with self.subTest(what):

                def edit(spec: str, before: str = before, after: str = after) -> str:
                    changed = body.replace(heading, "#### PWM LEDs (old)")
                    changed = changed.replace(old, "allowed with any load")
                    return spec.replace(body, f"{before}{body}{after}\n{changed}")

                found = self.spec_problems_after(edit)
                self.assertTrue(any(p.endswith(said) for p in found), found)

    def test_a_hidden_sentence_or_table_is_not_read(self) -> None:
        old = "**AWK has no declaration**"
        row = (
            "| `internal` | `RESET_VM`, once, best effort | `closed` | `board_unsafe` |"
        )
        header = "| After | Sent first | Handles then | If that reset fails |"
        table = SPEC[SPEC.index(header) : SPEC.index("- After `board_refused`")]
        self.assertIn(row, table)
        changed = table.replace(
            row, "| `internal` | `nothing` | `closed` | `nothing` |"
        )
        for before, after, said in (
            ("```\n", "```\n", None),
            ("~~~\n", "~~~\n", None),
            ("<!--\n", "-->\n", "an HTML comment is not allowed"),
            ("Write `<!--` to open.\n\n", "\nAnd `-->` to close.\n",
             "an HTML comment is not allowed"),
        ):  # fmt: skip
            with self.subTest(before=before):
                # The sentence is reworded; the old one sits hidden beside it.
                found = self.spec_problems_after(
                    lambda spec, b=before, a=after: spec.replace(
                        old, f"AWK is different.\n\n{b}{old}\n{a}"
                    )
                )
                wanted = said or "exactly once, not 0 times"
                self.assertTrue(any(p.endswith(wanted) for p in found), found)
                # The table is changed; the old one sits hidden above it.
                found = self.spec_problems_after(
                    lambda spec, b=before, a=after: spec.replace(
                        table, f"{b}{table}{a}\n{changed}"
                    )
                )
                self.assertTrue(any((said or "recovery") in p for p in found), found)
        # The only copy of a sentence, in an indented block or a link comment.
        for hidden in (f"    {old}", f"[//]: # ({old})"):
            with self.subTest(hidden):
                found = self.spec_problems_after(
                    lambda spec, h=hidden: spec.replace(
                        old, f"AWK differs.\n\n{h}\n\nThen", 1
                    )
                )
                self.assertTrue(all(p.endswith("is not allowed") for p in found), found)
                self.assertTrue(found)

    def test_the_tick_sketch_is_read_from_one_fence_in_its_section(self) -> None:
        start = SPEC.index("\ntick = {") + 1
        sketch = SPEC[start : SPEC.index("}", start) + 1]
        changed = sketch.replace("tick = {", "tick = { extra,")
        missing = "spec: cannot find the tick field list"
        rows = sketch.splitlines()
        split = "\n".join([*rows[:-1], "```", "", "```text", rows[-1]])
        for what, edit, said in (
            ("changed", lambda s: s.replace(sketch, changed),
             "spec: tick field 'extra' is missing from the fixture"),
            ("changed, with the old one in a fence before it",
             lambda s: f"```text\n{sketch}\n```\n\n" + s.replace(sketch, changed),
             missing),
            ("changed, with the old one in a fence after it",
             lambda s: s.replace(sketch, changed) + f"\n```text\n{sketch}\n```\n",
             missing),
            ("a second, indented copy",
             lambda s: s.replace(sketch, sketch + "\n  " + changed), missing),
            ("moved out of its fence",
             lambda s: s.replace(sketch, "") + f"\n{sketch}\n", missing),
            ("moved to another section",
             lambda s: s.replace(sketch, "").replace(
                 "## 4. Ejection\n", f"## 4. Ejection\n\n```text\n{sketch}\n```\n"),
             missing),
            ("its fence closed before the brace",
             lambda s: s.replace(sketch, split),
             missing),
        ):  # fmt: skip
            with self.subTest(what):
                self.assertIn(said, self.spec_problems_after(edit))

    def test_a_table_that_appears_twice(self) -> None:
        # The second copy could say anything; reading only the first is a skip.
        header = "| Kind | Channels |"
        twice = SPEC + f"\n\n{header}\n| --- | --- |\n| `Barometer` | `pressure` |\n"
        found = check_api.check(API, SCHEMA, twice, BVM04H, BVM01)
        self.assertTrue(any("appears 2 times" in p for p in found), found)
        with self.assertRaises(ValueError):
            check_api.table(twice, header)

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
