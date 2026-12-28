"""Freeze authored model/source/text fixtures before any upstream invocation."""

import hashlib
import json
from dataclasses import asdict
from pathlib import Path

from model import Limits, Refusal, Work, expected, validate


def literal(text):
    return {"literal": text}


def members(text):
    return {"members": sorted(set(text.encode("ascii")))}


def sequence(*children):
    return {"sequence": list(children)}


def choice(*children):
    return {"choice": list(children)}


def source(node, frontend):
    """Render only the authored conservative raw/simple-ASCII syntax.

    This does not derive semantics from an upstream parser or generated regex.
    Native acceptance and matching are still separate measured obligations.
    """
    if frontend not in ("rosie", "pomsky"):
        raise Refusal("unknown frontend")
    kind, value = next(iter(node.items()))
    if kind == "literal":
        if not value or any(not 32 <= ord(c) < 127 or c in '"\\' for c in value):
            raise Refusal("initial source fixture literal profile")
        return '"' + value + '"'
    if kind == "members":
        text = "".join(map(chr, value))
        if any(not (c.isascii() and (c.isalnum() or c == "_")) for c in text):
            raise Refusal("initial source fixture membership profile")
        return "[" + (text if frontend == "rosie" else '"' + text + '"') + "]"
    separator = " " if kind == "sequence" else (" / " if frontend == "rosie" else " | ")
    children = separator.join(source(child, frontend) for child in value)
    if frontend == "rosie":
        return "{" + children + "}"
    return "(" + children + ")"


def witness(node, pick):
    """One bounded sample, without enumerating a choice's Cartesian language."""
    kind, value = next(iter(node.items()))
    if kind == "literal":
        return value
    if kind == "members":
        return chr(value[pick % len(value)])
    if kind == "sequence":
        return "".join(witness(child, pick) for child in value)
    return witness(value[pick % len(value)], pick)


def authored():
    a, b, c = literal("a"), literal("b"), literal("c")
    return [
        ("disjoint-byte", choice(a, b)),
        ("overlapping-byte", choice(a, members("ab"))),
        ("duplicate-byte", choice(a, a)),
        ("class-arms", choice(members("012"), members("ab"))),
        ("three-way", choice(a, b, c)),
        ("four-way", choice(a, b, c, literal("d"))),
        ("shared-prefix", choice(literal("ab"), literal("ac"), literal("ad"))),
        ("shared-suffix", choice(literal("ax"), literal("bx"))),
        ("disjoint-words", choice(literal("cat"), literal("dog"))),
        ("longer-prefix", choice(literal("abcd"), literal("abce"))),
        ("overlap-sequence", choice(sequence(a, members("bc")), literal("ab"))),
        (
            "grouped-arms",
            choice(sequence(a, members("bc")), sequence(members("de"), literal("f"))),
        ),
        ("prefixed-choice", sequence(literal("id:"), choice(a, b))),
        ("suffixed-choice", sequence(choice(a, b), literal("!"))),
        (
            "continued-choice",
            sequence(literal("x"), choice(a, members("bc")), literal("y")),
        ),
        ("two-choices", sequence(choice(a, b), choice(a, c))),
        ("nested-choice", choice(choice(a, b), members("bc"))),
        ("nested-arm", choice(sequence(choice(a, b), literal("!")), literal("c!"))),
        (
            "grouped-continuation",
            sequence(choice(sequence(a, b), sequence(b, a)), literal("c")),
        ),
        ("slash-data", choice(literal("/"), literal("x"))),
        ("space-data", choice(literal("a "), literal(" b"))),
    ]


def build(frontend):
    if frontend not in ("rosie", "pomsky"):
        raise Refusal("unknown frontend")
    limits = Limits()
    patterns = []
    for identity, tree in authored():
        width = validate(tree, limits)
        texts = ["", *map(chr, range(128)), "é", "λ", "🙂", "漢", "\u0085", "\u00a0"]
        for pick in range(4):
            sample = witness(tree, pick)
            texts.extend(
                [
                    sample,
                    "x" + sample,
                    sample + "x",
                    "xx" + sample + "xx",
                    sample + sample,
                    "\0" + sample + "\0",
                    "🙂" + sample + "é",
                    "\n" + sample + "\r\n",
                    sample[:-1],
                ]
            )
        texts = list(dict.fromkeys(texts))
        if len(texts) > 512:
            raise Refusal("fixture text count")
        work = Work(limits.work)
        cells = [
            {"text": text, "expected_spans": expected(tree, text, work, limits)}
            for text in texts
        ]
        # Do not silently trim a pattern to fit the existing native driver.
        queries = sum(len(text) + 1 for text in texts)
        if queries > 2048:
            raise Refusal("native prefix query count")
        patterns.append(
            {
                "id": identity,
                "source": source(tree, frontend),
                "model": tree,
                "positive_byte_width": width,
                "model_work": work.used,
                "texts": cells,
            }
        )
    return {
        "schema_version": 1,
        "profile": frontend + "-fixed-width-choice-initial",
        "scope": "Finite synthetic fixed-width Boolean/span evidence; no full-language, population, performance or release claim.",
        "model_limits": asdict(limits),
        "pattern_count": len(patterns),
        "scope_cells": sum(len(p["texts"]) * 3 for p in patterns),
        "patterns": patterns,
    }


def freeze(destination):
    """The caller selects a fresh directory; existing evidence is immutable."""
    destination = Path(destination)
    destination.mkdir(parents=True, exist_ok=False)
    files = []
    for frontend in ("rosie", "pomsky"):
        result = build(frontend)
        path = destination / (frontend + "-independent-cases.json")
        data = (json.dumps(result, ensure_ascii=True, indent=2) + "\n").encode()
        path.write_bytes(data)
        files.append(
            {
                "path": path.name,
                "bytes": len(data),
                "sha256": hashlib.sha256(data).hexdigest(),
                "patterns": result["pattern_count"],
                "scope_cells": result["scope_cells"],
            }
        )
    recipes = {
        name: hashlib.sha256((Path(__file__).parent / name).read_bytes()).hexdigest()
        for name in ("cases.py", "model.py", "test_model.py")
    }
    manifest = {"recipes": recipes, "files": files}
    (destination / "cases-manifest.json").write_text(
        json.dumps(manifest, indent=2) + "\n"
    )
    return manifest


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    print(json.dumps(freeze(args.destination), indent=2))
