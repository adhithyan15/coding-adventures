"""Tests for PG-3: the generated schema files and the cross-check harness.

``pg3_crosscheck.py`` proves that the Rust ``pgraph`` and this Python reference agree.
A harness is only as good as its corpus, so most of these tests are about the corpus:
it is deterministic, half valid, covers every check, every mutation class and every
value shape, and each mutated case really fails the check it is aimed at.

The end-to-end run needs the two Rust builds. It runs when ``PGRAPH`` (a release
``pgraph``) and ``PGRAPH_CONTROL`` (one built with ``--features control-skip-v5``) are
set, and is skipped otherwise. ``$T`` is a directory you own that no one else can
write (not a fixed name in a shared ``/tmp``):

    cargo build --release -p adj-provenance-graph --target-dir $T/main
    cargo build --release -p adj-provenance-graph --target-dir $T/control --features control-skip-v5
    PGRAPH=$T/main/release/pgraph PGRAPH_CONTROL=$T/control/release/pgraph \\
        python3 -m pytest -q test_pg3.py

All documents are synthetic (made by the generator); no VAERS text is used.
"""

from __future__ import annotations

import json
import os
import random
import stat
import sys
from collections import Counter

import pytest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import gen_schemas as G  # noqa: E402
import pg as P  # noqa: E402
import pg3_crosscheck as X  # noqa: E402
import verify as V  # noqa: E402

#: Mutation classes that cannot apply to ADJ109 graphs: its schema has no value types
#: (so no Quantity or TimeRef node and no value object to edit) and no Discarded type.
#: (``V7:value_on_fact`` does apply: it puts a value on a Fact.)
NOT_FOR_ADJ109 = {("V7", c) for c in X.MUTATIONS["V7"] if c != "value_on_fact"} \
    | {("V8", "dup_key_nested"), ("V9", "add_discarded")}


@pytest.fixture(scope="module")
def corpus() -> list[X.Item]:
    return X.make_corpus(seed=7, per_schema=240, heavy=1)


@pytest.fixture(scope="module")
def schemas() -> dict[str, P.Schema]:
    return {name: X.load_schema(name) for name in X.SCHEMA_NAMES}


@pytest.fixture(scope="module")
def results(corpus, schemas) -> list[dict]:
    return [X.python_result(item, schemas[item.schema]) for item in corpus]


# ---------------------------------------------------------------------------------------
# The schema files
# ---------------------------------------------------------------------------------------

@pytest.mark.parametrize("name", sorted(G.SCHEMAS))
def test_each_schema_file_equals_its_python_definition(name):
    with open(G.path_of(name), encoding="utf-8") as fh:
        text = fh.read()
    assert text == G.SCHEMAS[name].to_json()                 # the file is what to_json writes
    assert P.Schema.from_json(text) == G.SCHEMAS[name]       # and reads back as the same Schema
    assert X.load_schema(name) == G.SCHEMAS[name]            # which is what the harness uses


def test_gen_schemas_check_and_rewrite(tmp_path, monkeypatch, capsys):
    assert G.main(["--check"]) == 0                          # the checked-in files are current
    monkeypatch.setattr(G, "path_of", lambda name: str(tmp_path / f"{name}.json"))
    assert G.main(["--check"]) == 1                          # missing files are stale
    assert "stale schema files: adj109, adj110" in capsys.readouterr().out
    assert G.main([]) == 0                                   # write them
    assert G.main(["--check"]) == 0
    (tmp_path / "adj110.json").write_text("{}", encoding="utf-8")
    assert G.main(["--check"]) == 1


# ---------------------------------------------------------------------------------------
# The corpus
# ---------------------------------------------------------------------------------------

def test_the_corpus_is_deterministic():
    a, b = X.make_corpus(3, 30), X.make_corpus(3, 30)
    assert [(i.label, i.doc, i.raw, i.atom) for i in a] == [(i.label, i.doc, i.raw, i.atom) for i in b]
    assert [i.raw for i in X.make_corpus(4, 30)] != [i.raw for i in a]


def test_the_corpus_is_half_valid_with_heavy_cases(corpus):
    per = Counter((i.schema, i.label == "valid") for i in corpus)
    heavy = len(X.V8_HEAVY)
    for name in X.SCHEMA_NAMES:
        assert per[(name, True)] == 120
        assert per[(name, False)] == 120 + heavy
        assert {i.label for i in corpus if i.schema == name and i.label.removeprefix("V8:") in X.V8_HEAVY} \
            == {f"V8:{c}" for c in X.V8_HEAVY}


def test_every_check_is_aimed_at_and_fires(corpus, results):
    groups = Counter(i.label.split(":")[0] for i in corpus)
    assert set(groups) == {"valid", *X.CHECKS}
    for item, py in zip(corpus, results, strict=True):
        assert X.aimed_check_fired(item, py), (item.schema, item.label, py["codes"])


def test_a_small_corpus_already_draws_most_classes(corpus):
    # A small corpus already draws most classes; the full run (12,000 per schema) draws
    # all of them (results/pg3_crosscheck.json, per_class).
    drawn = {tuple(i.label.split(":")) for i in corpus if i.label != "valid"}
    assert len(drawn) > 0.6 * sum(len(c) for c in X.MUTATIONS.values())


def _apply(name: str, schema: P.Schema, check: str, cls: str, n: int):
    """Apply one class to fresh graphs until it has applied ``n`` times."""
    rng = random.Random(f"{name}/{check}/{cls}")
    out = []
    for _ in range(400):
        doc = X.make_document(rng)
        g = X.make_graph(rng, doc, schema)
        raw = P.dumps(g)
        case = X.Case(doc.data, g, raw, schema, [m.id for m in g.nodes if m.kind == "Sentence"],
                      [(t.start, t.end) for _, _, ts in doc.sentences for t in ts if t.kind in ("word", "foreign")])
        got = X.MUTATIONS[check][cls](rng, case)
        if got is not None:
            out.append((case, got))
            if len(out) == n:
                break
    return out


@pytest.mark.parametrize("name", X.SCHEMA_NAMES)
@pytest.mark.parametrize("check,cls", [(c, k) for c in X.MUTATIONS for k in sorted(X.MUTATIONS[c])])
def test_each_mutation_class_fails_its_check(name, check, cls, schemas):
    schema = schemas[name]
    applied = _apply(name, schema, check, cls, 6)
    if name == "adj109" and (check, cls) in NOT_FOR_ADJ109:
        assert applied == []
        return
    assert len(applied) == 6
    for case, (doc, raw) in applied:
        rep = V.verify(raw, doc, schema)
        if check == "V9":                                    # a measure: still valid, but it moved
            before = V.verify(case.raw, case.doc, schema).unaccounted_bytes
            assert rep.ok and rep.unaccounted_bytes != before
        else:
            assert check in rep.checks_failed(), (check, cls, rep.failures)


@pytest.mark.parametrize("cls", sorted(X.V8_HEAVY))
def test_the_heavy_cases_fail_v8_only(cls, schemas):
    rng = random.Random(cls)
    doc = X.make_document(rng)
    g = X.make_graph(rng, doc, schemas["adj110"])
    case = X.Case(doc.data, g, P.dumps(g), schemas["adj110"], [], [])
    d, r = X.V8_HEAVY[cls](rng, case)
    assert V.verify(r, d, schemas["adj110"]).checks_failed() == {"V8"}


def test_valid_graphs_carry_every_value_shape_and_comparison(corpus, results):
    shapes: Counter = Counter()
    for item in corpus:
        if item.label == "valid":
            for n in json.loads(item.raw)["nodes"]:
                shapes[n.get("value", {}).get("t")] += 1
                shapes["score" if "score" in n else "no score"] += 1
    assert shapes["quantity"] and shapes["date"] and shapes["duration"] and shapes["score"]
    rels = Counter(line.rsplit(", ", 1)[1] for r in results for line in (r["cmp"] or ()))
    assert set(rels) == {"lt)", "eq)", "gt)"}


def test_bad_atoms_are_drawn_and_refused(corpus, results):
    bad = [(i, r) for i, r in zip(corpus, results, strict=True) if not P.WORD.fullmatch(i.atom)]
    assert bad
    assert all(r["atom_ok"] is False and r["lowered"] is None and r["cmp"] is None for _, r in bad)


def test_documents_are_synthetic_and_exercise_utf8(corpus):
    docs = [i.doc for i in corpus if i.label == "valid"]
    assert any(b >= 0x80 for d in docs for b in d)            # multi-byte characters occur
    words = set(X.FILLER) | set(X.MENTION_WORDS)
    text = b" ".join(docs).decode("utf-8")
    assert any(w in text for w in words)


# ---------------------------------------------------------------------------------------
# The batch protocol and the comparison
# ---------------------------------------------------------------------------------------

def test_batch_line_carries_the_exact_bytes():
    item = X.Item("adj110", "valid", b"d\xc3\xa9", '{"a":"é"}'.encode(), "c0")
    line = json.loads(X.batch_line(item))
    assert line == {"doc_hex": "64c3a9", "atom": "c0", "graph": '{"a":"é"}'}
    assert X.batch_line(item).isascii()
    hostile = X.Item("adj110", "V8:x", b"", b'{"a":"\xff"}', "c0")
    line = json.loads(X.batch_line(hostile))
    assert "graph" not in line and bytes.fromhex(line["graph_hex"]) == hostile.raw


def test_python_result_for_unparseable_and_unnumbered_graphs(schemas):
    r = X.python_result(X.Item("adj110", "V8:x", b"", b"not json", "c0"), schemas["adj110"])
    assert (r["ok"], r["codes"], r["rewrite"], r["unaccounted"]) == (False, ["V8"], None, None)
    assert r["atom_ok"] is True and r["lowered"] is None


def test_differing_fields_and_summarize():
    items = [X.Item("adj110", "valid", b"", b"", "c0"), X.Item("adj110", "V5:rel", b"", b"", "c0"),
             X.Item("adj109", "V9:drop_leaf", b"", b"", "c0")]
    base = {f: None for f in X.FIELDS}
    py = [{**base, "ok": True, "codes": [], "lowered": ["a", "b"], "cmp": ["c"]},
          {**base, "ok": False, "codes": ["V5"]},
          {**base, "ok": True, "codes": [], "lowered": [], "cmp": []}]
    rs = [dict(py[0]), {**py[1], "codes": [], "ok": True}, {**py[2], "unaccounted": 3}]
    assert X.differing_fields(py[0], rs[0]) == []
    assert X.differing_fields(py[1], rs[1]) == ["ok", "codes"]
    s = X.summarize(items, py, rs)
    assert (s["graphs"], s["agree"], s["disagree"]) == (3, 1, 2)
    assert s["per_check"] == {"valid": {"cases": 1, "agree": 1, "disagree": 0, "aimed_check_fired": 1},
                              "V5": {"cases": 1, "agree": 0, "disagree": 1, "aimed_check_fired": 1},
                              "V9": {"cases": 1, "agree": 0, "disagree": 1, "aimed_check_fired": 1}}
    assert s["per_class"]["adj110/V5:rel"] == {"cases": 1, "agree": 0, "disagree": 1}
    assert s["disagreeing_fields"] == {"codes": 1, "ok": 1, "unaccounted": 1}
    assert s["python_codes"] == {"V5": 1}
    assert s["facts_compared"] == {"cmp_lines": 1, "lowered_lines": 2, "valid_graphs": 2}


# ---------------------------------------------------------------------------------------
# Running pgraph
# ---------------------------------------------------------------------------------------

def _script(tmp_path, body: str) -> str:
    path = tmp_path / "fake-pgraph"
    path.write_text(f"#!/bin/sh\n{body}\n", encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IXUSR)
    return str(path)


@pytest.mark.skipif(os.name == "nt", reason="the fake pgraph is a shell script")
def test_run_batch_refuses_a_crash_or_a_short_answer(tmp_path):
    with pytest.raises(RuntimeError, match=r"failed \(3\)"):
        X.run_batch(_script(tmp_path, "exit 3"), "adj110", ["{}"], str(tmp_path))
    with pytest.raises(RuntimeError, match="wrote 0 lines for 1"):
        X.run_batch(_script(tmp_path, "cat > /dev/null; exit 1"), "adj110", ["{}"], str(tmp_path))
    out, seconds = X.run_batch(_script(tmp_path, "cat"), "adj110", ['{"x":1}', "[2]"], str(tmp_path))
    assert out == [{"x": 1}, [2]] and seconds >= 0


def test_build_runs_cargo_for_both_binaries(monkeypatch, tmp_path):
    calls = []
    monkeypatch.setattr(X.subprocess, "run", lambda args, check: calls.append(args))
    main, control = X.build(str(tmp_path))
    exe = "pgraph.exe" if os.name == "nt" else "pgraph"
    assert (main, control) == (str(tmp_path / "main" / "release" / exe), str(tmp_path / "control" / "release" / exe))
    assert [c[-2:] for c in calls] == [["--target-dir", str(tmp_path / "main")],
                                       ["--features", "control-skip-v5"]]
    assert all(c[:3] == ["cargo", "build", "--release"] and "--locked" in c for c in calls)


def test_main_needs_both_binaries():
    with pytest.raises(SystemExit) as e:
        X.main(["--pgraph", "/nonexistent"])
    assert e.value.code == 2


PGRAPH, CONTROL = os.environ.get("PGRAPH"), os.environ.get("PGRAPH_CONTROL")


@pytest.mark.skipif(not (PGRAPH and CONTROL), reason="set PGRAPH and PGRAPH_CONTROL to the two Rust builds")
def test_end_to_end_rust_agrees_and_the_control_does_not(tmp_path, capsys):
    out = tmp_path / "pg3.json"
    code = X.main(["--pgraph", PGRAPH, "--control", CONTROL, "--seed", "11", "--per-schema", "400",
                   "--heavy", "1", "--out", str(out)])
    doc = json.loads(out.read_text(encoding="utf-8"))
    assert code == 0, capsys.readouterr().out
    assert doc["rust"]["disagree"] == 0 and doc["rust"]["agree"] == doc["corpus"]["graphs"] == 806
    assert doc["control"]["disagree"] > 0
    assert set(doc["control"]["disagreeing_fields"]) >= {"codes"}
    assert all(c["aimed_check_fired"] == c["cases"] for c in doc["rust"]["per_check"].values())
    assert "graphs/s" in capsys.readouterr().out


def test_safe_target_dir_refuses_shared_or_linked_dirs(tmp_path):
    fresh = X.safe_target_dir(None)
    try:
        assert os.path.isdir(fresh) and (os.name != "posix" or stat.S_IMODE(os.stat(fresh).st_mode) == 0o700)
    finally:
        os.rmdir(fresh)
    own = tmp_path / "own"
    own.mkdir(mode=0o700)
    assert X.safe_target_dir(str(own)) == str(own)
    link = tmp_path / "link"
    link.symlink_to(own)
    with pytest.raises(SystemExit):
        X.safe_target_dir(str(link))
    if os.name == "posix":
        own.chmod(0o777)
        with pytest.raises(SystemExit):
            X.safe_target_dir(str(own))
