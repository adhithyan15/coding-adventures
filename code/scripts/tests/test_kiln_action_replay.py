"""Replay vectors shared by the Python and Go change reducers (KILN22 3.4).

The vectors are built here, answered by the Python reducer, and committed for
the Go test to check (code/programs/go/kiln/internal/pilot/replay_test.go).
This test fails if the committed file no longer matches what Python says.

Regenerate with: python3 code/scripts/tests/test_kiln_action_replay.py --write
"""

from __future__ import annotations

import json
import pathlib
import sys
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "code/programs/go/kiln/ci"))
import change_shards

VECTORS = ROOT / "code/programs/go/kiln/internal/pilot/testdata/replay-vectors.json"
BITSET = ROOT / "code/packages/go/bitset/CHANGELOG.d"
ACTION = "@actions:action:unit"
DIGEST = "a" * 64


def action(**over):
    value = {"rule": "r", "inputs": ["src/a", "../x/f"], "uses": ["install", "dep:pbt"],
             "outputs": ["out/r"], "tests": ["suite > caf\u00e9 \"q\" \\ \u2028 \U0001F600"],
             "removed_tests": [], "why": "because"}
    value.update(over)
    return value


def change(key, value, previous=()):
    return {"key": key, "previous": sorted(previous), "value": value}


def shard(changes, package="x/y", note="n", schema="kiln-change/1"):
    block = {"schema": schema, "package": package, "note": note, "changes": changes}
    return json.dumps(block, ensure_ascii=False, indent=1).encode()


def named(*shards):
    return {f"kiln-{change_shards.digest(s)}.json": s for s in shards}


def cases():
    one = change(ACTION, action())
    first = change_shards.digest(change_shards.canonical(one))
    left = change(ACTION, action(why="left"), [first])
    right = change(ACTION, action(why="right"), [first])
    tips = [change_shards.digest(change_shards.canonical(c)) for c in (left, right)]
    merged = change(ACTION, action(why="both"), tips)
    file_value = {"sha256": DIGEST, "mode": 420}
    recipe = {"inputs": ["*.go"], "outputs": ["a"], "tools": ["go"],
              "build": [["go", "x"]], "test": [["go", "y"]]}
    def ident(c):
        return change_shards.digest(change_shards.canonical(c))

    # The table of KILN22 section 3.4: A declares a file, T is its tombstone.
    def file_change(value, *previous):
        return change("@file:src/old.ts", value, [ident(p) for p in previous])

    declare = file_change({"role": "source"})
    tombstone = file_change(None, declare)
    again = file_change({"role": "source"}, tombstone)
    unnamed = file_change({"role": "test"})
    concurrent = file_change({"role": "config"}, declare)
    resolved = file_change({"role": "doc"}, concurrent, tombstone)
    missing = change("@file:src/old.ts", None, [DIGEST])

    def filed(path, value):
        return named(shard([change("@file:" + path, value)]))

    def acted(**over):
        return named(shard([change(ACTION, action(**over))]))

    record = {"role": "doc"}
    good = {
        "nothing": {},
        "declare": named(shard([declare])),
        "tombstone": named(shard([declare]), shard([tombstone])),
        "re-add": named(shard([declare]), shard([tombstone]), shard([again])),
        "copied-back declaration": named(shard([declare]), shard([tombstone]),
                                         shard([declare], note="copied")),
        "the fork resolved": named(shard([declare]), shard([tombstone]),
                                   shard([concurrent]), shard([resolved])),
        "every role": named(shard([change("@file:" + r, {"role": r})
                                   for r in ("source", "test", "config", "doc")])),
        "a fetch output": acted(rule="npm-ci", outputs=["node_modules/**"]),
        "a dependency's fetch output": acted(rule="npm-ci", outputs=["../pbt/node_modules/**"]),
        "one action": named(shard([one])),
        "a removed action": named(shard([one]), shard([change(ACTION, None, [first])])),
        "a settled fork": named(shard([one]), shard([left]), shard([right]), shard([merged])),
        "a file and a recipe": named(shard([change("a.go", file_value), change("@recipe", recipe)])),
        "records are ignored": {**named(shard([one])), "pilot/run-1.json": b"not json"},
        "other names are ignored": {**named(shard([one])), "_meta.md": b"# x"},
    }
    bad = {
        "re-add not naming the tombstone": named(
            shard([declare]), shard([tombstone]), shard([unnamed])),
        "tombstone of nothing": filed("x", None),
        "concurrent delete and change": named(
            shard([declare]), shard([tombstone]), shard([concurrent])),
        "tombstone with a missing predecessor": named(shard([missing])),
        "glob input": acted(inputs=["src/**"]),
        "star input": acted(inputs=["src/*.ts"]),
        "class input": acted(inputs=["src/[a].ts"]),
        "question input": acted(inputs=["src/?.ts"]),
        "glob output": acted(outputs=["dist/**"]),
        "another rule's fetch pattern": acted(outputs=["node_modules/**"]),
        "fetch with another pattern": acted(rule="npm-ci", outputs=["dist/**"]),
        "fetch with a lookalike": acted(rule="npm-ci", outputs=["x_node_modules/**"]),
        "fetch under a pattern": acted(rule="npm-ci", outputs=["*/node_modules/**"]),
        "file role": filed("x", {"role": "other"}),
        "file without role": filed("x", {}),
        "file unknown field": filed("x", {**record, "why": "w"}),
        "file pattern": filed("src/*.ts", record),
        "file class": filed("src/[a].ts", record),
        "file space": filed("src/a b.ts", record),
        "file leaves": filed("../x", record),
        "file dot": filed("./x", record),
        "file absolute": filed("/x", record),
        "file empty": filed("", record),
        "file backslash": filed("a\\b", record),
        "file too long": filed("a" * 201, record),
        "unsettled fork": named(shard([one]), shard([left]), shard([right])),
        "missing predecessor": named(shard([left])),
        "wrong name": {"kiln-" + DIGEST + ".json": shard([one])},
        "other package": named(shard([one], package="x/z")),
        "other schema": named(shard([one], schema="kiln-change/2")),
        "blank note": named(shard([one], note=" \u3000 ")),
        "no changes": named(shard([])),
        "same key twice": named(shard([one, change(ACTION, None)])),
        "unknown field": named(shard([change(ACTION, action(extra=1))])),
        "no why": named(shard([change(ACTION, action(why=" "))])),
        "bad rule": named(shard([change(ACTION, action(rule="a b"))])),
        "no inputs": named(shard([change(ACTION, action(inputs=[]))])),
        "absolute input": named(shard([change(ACTION, action(inputs=["/etc"]))])),
        "dot dot inside": named(shard([change(ACTION, action(inputs=["a/../b"]))])),
        "repeated test": named(shard([change(ACTION, action(tests=["t", "t"]))])),
        "newline in a test": named(shard([change(ACTION, action(tests=["a\nb"]))])),
        "bad use": named(shard([change(ACTION, action(uses=["a:b:c"]))])),
        "bad action name": named(shard([change("@actions:action:a/b", action())])),
        "other at key": named(shard([change("@tests", None)])),
        "path key": named(shard([change("a/b", None)])),
        "file mode": named(shard([change("a.go", {"sha256": DIGEST, "mode": 493})])),
        "mode as float": named(shard([change("a.go", file_value)]).replace(b"420", b"420.0")),
        "recipe without tools": named(shard([change("@recipe", {**recipe, "tools": []})])),
        "recipe unknown tool": named(shard([change("@recipe", {**recipe, "build": [["sh"]]})])),
        "recipe recursive glob": named(shard([change("@recipe", {**recipe, "inputs": ["**"]})])),
        "duplicate field": named(shard([one]).replace(b'"note": "n"', b'"note": "n", "note": "n"')),
        "trailing data": named(shard([one]) + b"{}"),
        "not UTF-8": named(shard([one]).replace(b"because", b"\xff")),
        "lone surrogate": named(shard([one]).replace(b"because", b"\\ud800")),
        "not an object": named(b"[]"),
    }
    out = [{"name": n, "package": "x/y", "forks": False, "shards": s} for n, s in good.items()]
    out += [{"name": n, "package": "x/y", "forks": False, "shards": s} for n, s in bad.items()]
    out.append({"name": "fork allowed", "package": "x/y", "forks": True,
                "shards": bad["unsettled fork"]})
    real = {p.name: p.read_bytes() for p in sorted(BITSET.glob("kiln-*.json"))}
    out.append({"name": "go/bitset", "package": "go/bitset", "forks": False, "shards": real})
    return out


def answered():
    out = []
    for case in cases():
        try:
            state = change_shards.replay(case["shards"], case["package"], allow_forks=case["forks"])
        except (ValueError, UnicodeError, TypeError, KeyError):
            state = None
        # Bytes that are not UTF-8 cannot travel in JSON; a lone byte is kept
        # as a lone surrogate, which the Go test refuses just the same.
        shards = {n: d.decode("utf-8", "surrogateescape") for n, d in case["shards"].items()}
        out.append({**case, "shards": shards, "state": state})
    return out


def rendered():
    return json.dumps(answered(), indent=1, sort_keys=True) + "\n"


class ReplayVectors(unittest.TestCase):
    def test_committed_vectors_are_current(self):
        self.assertEqual(VECTORS.read_text(), rendered())

    def test_python_refuses_what_it_should(self):
        by_name = {v["name"]: v["state"] for v in answered()}
        self.assertIsNotNone(by_name["one action"])
        self.assertIsNotNone(by_name["go/bitset"])
        self.assertIsNone(by_name["unknown field"])


if __name__ == "__main__":
    if sys.argv[1:] == ["--write"]:
        VECTORS.parent.mkdir(parents=True, exist_ok=True)
        VECTORS.write_text(rendered())
    else:
        unittest.main()
