"""Pure, optional clause-local rereading and model-free trace replay.

The same reader sees the exact first-pass source slice. Only a candidate that
retains the entire slice as one frame can supply new attributes, including
polarity. No references, added source words, changed quotes or new frames enter.
"""
import core
from pointer.contract import ATTRIBUTES


def first_frames(source, first):
    if not isinstance(source, bytes) or not 1 <= len(source) <= 128:
        raise core.Invalid("clause refinement requires 1..128 original bytes")
    validated = core.validate(source, first)
    if first["discards"] or len(first["items"]) > 128:
        raise core.Invalid("unsupported first-pass discards/frame budget")
    occupied = bytearray(len(source))
    for item in validated["items"]:
        span = item["span"]
        if any(occupied[span["start"]:span["end"]]):
            raise core.Invalid("clause refinement requires disjoint spans")
        occupied[span["start"]:span["end"]] = b"\1" * (span["end"] - span["start"])
    return validated["items"]


def replay(source, first, trace):
    frames = first_frames(source, first)
    if (not isinstance(trace, dict) or set(trace) != {"format", "trials", "model_calls"}
            or trace["format"] != "clause_refinement_v1" or not isinstance(trace["trials"], list)
            or len(trace["trials"]) != len(frames) or type(trace["model_calls"]) is not int
            or trace["model_calls"] != len(frames) + 1 or len(core.canonical(trace)) > 256 * 1024):
        raise core.Invalid("invalid clause refinement trace")
    result = {"items": [], "discards": []}
    for original, item, trial in zip(first["items"], frames, trace["trials"], strict=True):
        if (not isinstance(trial, dict) or set(trial) != {"span", "candidate", "withheld"}
                or trial["span"] != item["span"] or not isinstance(trial["withheld"], list)
                or len(trial["withheld"]) > 256):
            raise core.Invalid("clause candidate context differs")
        span = item["span"]
        source_slice = source[span["start"]:span["end"]]
        candidate = core.validate(source_slice, trial["candidate"])
        selected = original
        if len(candidate["items"]) == 1 and not candidate["discards"]:
            refined = candidate["items"][0]
            if refined["span"]["start"] == 0 and refined["span"]["end"] == len(source_slice):
                selected = {**original, **{key: refined[key] for key in ATTRIBUTES}}
        result["items"].append(selected)
    core.validate(source, result)
    return result


def refine(source, first, infer):
    trials = []
    for item in first_frames(source, first):
        span = item["span"]
        candidate, withheld = infer(source[span["start"]:span["end"]])
        trials.append({"span": span, "candidate": candidate, "withheld": withheld})
    trace = {"format": "clause_refinement_v1", "trials": trials, "model_calls": len(trials) + 1}
    return replay(source, first, trace), trace
