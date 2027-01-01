"""Validate completed physical BMP388 traces against each conversion's bytes."""

from __future__ import annotations

import argparse
import importlib.util
import json
from pathlib import Path

import analyze

REF_PATH = Path(__file__).resolve().parents[1] / "devices/bmp388_reference.py"
spec = importlib.util.spec_from_file_location("bmp388_reference", REF_PATH)
reference = importlib.util.module_from_spec(spec)
spec.loader.exec_module(reference)

ADDRESS = 0x76


def check_trial(trial: dict) -> tuple[int, int, int]:
    header = trial["hdr"]
    if not trial["intact"] or header.get("overflow") != "0" or header.get("status") != "0":
        raise ValueError("unsealed, truncated or failed conversion")
    records = trial["events"]
    if int(header["n"]) != len(records):
        raise ValueError("inconsistent event count")
    events = iter(event[:3] for event in records)

    def expect(effect):
        actual = next(events, None)
        if actual != effect:
            raise ValueError(f"expected I2C event {effect}, saw {actual}")

    def read(register):
        expect((9, ADDRESS, register))
        event = next(events, None)
        if event is None or event[:2] != (10, ADDRESS) or not 0 <= event[2] <= 255:
            raise ValueError(f"invalid read of BMP388 register {register:#04x}")
        return event[2]

    expect((8, 0, 0))
    if read(0) != 0x50:
        raise ValueError("unexpected BMP388 chip ID")
    for register, value in ((0x1B, 0), (0x1C, 0), (0x1B, 0x13)):
        expect((9, ADDRESS | 0x80, (register << 8) | value))
    expect((5, 0, 10))
    if read(3) & 0x60 != 0x60:
        raise ValueError("BMP388 conversion did not become ready")
    packed = reference.compensate(read)
    expect((11, 0, 0))
    if next(events, None) is not None:
        raise ValueError("unexpected effects after I2C close")
    if packed == 0 or header.get("kind") != "4" or int(header["value"]) != packed:
        raise ValueError("reported pressure and temperature differ from the reference")
    call = int(header["call"])
    sleep = sum(analyze.cyc(event[3], event[4]) for event in records if event[0] == 5)
    span = analyze.cyc(records[0][3], records[-1][4])
    hooks = sum(analyze.cyc(event[3], event[4]) for event in records)
    if not 0 <= sleep <= hooks <= span <= call:
        raise ValueError("effects fall outside the call or overlap")
    return packed, call - sleep, span - hooks


def check(path: Path) -> dict:
    boot, meta, trials, boots = analyze.parse_collect(path)
    requested = int(meta.get("trials", "0"))
    if (not boot or not boots or requested <= 0 or len(trials) != requested
            or "#BVMERR" in path.read_text()):
        raise ValueError("incomplete sensor collection")
    results = [check_trial(trial) for trial in trials]
    return {"board": boot["board"], "mode": boot["mode"], "verified_conversions": requested,
            "pressure_pa": analyze.summarize([packed >> 14 for packed, _, _ in results]),
            "centi_celsius": analyze.summarize([(packed & 0x3FFF) - 4000 for packed, _, _ in results]),
            "full_minus_sleep_cycles": analyze.summarize([call for _, call, _ in results]),
            "effect_region_net_cycles": analyze.summarize([span for _, _, span in results])}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", type=Path)
    args = parser.parse_args()
    try:
        print(json.dumps(check(args.trace), indent=2))
    except ValueError as error:
        parser.exit(1, f"{error}\n")
