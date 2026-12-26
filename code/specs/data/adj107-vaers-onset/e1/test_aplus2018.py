"""Tests for e1/aplus2018.py (19.21). Everything here is made up: no VAERS row is read.

The trainer is stood in for: the real one needs minutes of warm-up steps. Its full-length runs
are random weights and a record of the shape train.py writes; ``evaluate.py cands`` and ``plus``
then run for real on the synthetic dev split.
"""

from __future__ import annotations

import argparse
import contextlib
import hashlib
import io
import json
from dataclasses import replace
from pathlib import Path

import e1_freeze as FZ  # first: it puts the experiment's directories on the path
import pytest

# isort: split
import aplus2018 as A
import e1_pins as P
import encoder_torch
import evaluate as EV
from test_e1 import make_records, sha


def test_environment_pins():
    good = dict(A.PINNED)
    A.check_environment(good.__getitem__, ("3", "12", "3"))
    with pytest.raises(FZ.Refused, match="Python 3.12"):
        A.check_environment(good.__getitem__, ("3", "10", "12"))
    with pytest.raises(FZ.Refused, match="jax 0.6.2 is installed"):
        A.check_environment({**good, "jax": "0.6.2"}.__getitem__, ("3", "12", "3"))


def test_arm_e_and_the_a_arms_share_one_interpreter_and_numpy():
    assert encoder_torch.PYTHON == A.PYTHON == ("3", "12")
    assert encoder_torch.VERSIONS["numpy"] == A.PINNED["numpy"] == "2.5.5"


def test_the_2018_names_cannot_collide_with_the_2019_ones():
    names = {FZ.aplus2018_name(v, str(s), c) for v in A.VARIANTS for s in A.SEEDS for c in A.CKPTS}
    assert len(names) == 18 and all(n.startswith("aplus2018-") for n in names)
    assert FZ.FILE_NAME.fullmatch(FZ.aplus2018_name("v2", "1", 3000))


@pytest.fixture
def data(tmp_path):
    reports = tmp_path / "reports.jsonl"
    reports.write_text("".join(json.dumps(r) + "\n" for r in make_records()))
    return reports, replace(P.PRODUCTION, reports_sha256=sha(reports))


def train_args(reports, tmp, seed=0, neg_mask=False):
    return argparse.Namespace(reports=reports, out=tmp / "weights", meta=tmp / "records" / "meta.json", seed=seed,
                              neg_mask=neg_mask)


def fake_trainer(seen: list):
    """Writes files under the names ``extractor/train.py`` uses (it is pinned by digest, so its
    names cannot change unnoticed). The real one needs 150 warm-up steps at least: minutes."""

    def run(argv):
        ap = argparse.ArgumentParser()
        for flag in ("--reports", "--out", "--meta", "--seed"):
            ap.add_argument(flag, required=True)
        ap.add_argument("--neg-mask", action="store_true")
        a = ap.parse_args(argv)
        seen.append(argv)
        stem = f"{'adj107v2' if a.neg_mask else 'adj107'}_s{a.seed}"
        for step in A.CKPTS:
            (Path(a.out) / f"{stem}.step{step}.npz").write_text(f"{stem} {step}")
        Path(a.meta).write_text(json.dumps(dict(reports_sha256=sha(Path(a.reports)),
                                                checkpoints={str(c): {} for c in A.CKPTS})))
        return 0

    return run


@pytest.mark.parametrize("neg_mask,tag", [(False, "adj107"), (True, "adj107v2")])
def test_train_calls_the_trainer_and_renames_its_checkpoints(tmp_path, data, neg_mask, tag):
    reports, pins = data
    a, seen = train_args(reports, tmp_path, seed=1, neg_mask=neg_mask), []
    A.cmd_train(a, pins=pins, trainer=fake_trainer(seen))
    want = [f"aplus2018-{tag}_s1.step{c}.npz" for c in A.CKPTS]
    assert sorted(p.name for p in a.out.iterdir()) == want           # no staging folder left
    assert (a.out / want[0]).read_text() == f"{tag}_s1 1000"
    assert ("--neg-mask" in seen[0]) is neg_mask and "--steps" not in seen[0]
    with pytest.raises(FZ.Refused, match="already holds"):
        A.cmd_train(a, pins=pins, trainer=lambda argv: pytest.fail("must not train again"))


def test_the_trainers_arguments_and_names_are_what_this_program_expects():
    """The fake above stands for these lines of the pinned trainer."""
    source = (A.HERE.parent / "extractor" / "train.py").read_text()
    assert 'os.path.join(a.out, f"{tag}_s{a.seed}")' in source
    assert 'tag = "adj107v2" if a.neg_mask else "adj107"' in source
    for flag in ("--reports", "--out", "--meta", "--seed", "--neg-mask"):
        assert f'"{flag}"' in source


def test_train_refuses_other_reports_and_a_failed_trainer(tmp_path, data):
    reports, pins = data
    a = train_args(reports, tmp_path)
    with pytest.raises(FZ.Refused, match="reports"):
        A.cmd_train(a, pins=replace(pins, reports_sha256="0" * 64), trainer=lambda argv: 0)
    with pytest.raises(FZ.Refused, match="exited 1"):
        A.cmd_train(a, pins=pins, trainer=lambda argv: 1)
    with pytest.raises(FZ.Refused, match="--seed"):
        A.cmd_train(train_args(reports, tmp_path, seed=3), pins=pins, trainer=lambda argv: 0)


@pytest.fixture(scope="module")
def chain(tmp_path_factory):
    """Weights and records for three seeds, as the run script leaves them."""
    import adj107_core as C
    import jax

    tmp = tmp_path_factory.mktemp("chain")
    reports = tmp / "reports.jsonl"
    reports.write_text("".join(json.dumps(r) + "\n" for r in make_records()))
    weights, records = tmp / "weights", tmp / "records"
    weights.mkdir()
    records.mkdir()
    k = 0
    for s in A.SEEDS:
        cands = []
        for variant, (_, recorded) in A.VARIANTS.items():
            checkpoints = {}
            for step in A.CKPTS:
                k += 1
                params = C.init(jax.random.PRNGKey(k))
                path = weights / FZ.aplus2018_name(variant, str(s), step)
                C.save_weights(params, str(path))
                checkpoints[str(step)] = dict(weights_sha256=C.weights_sha256(params))
                out = tmp / f"cands-{variant}-s{s}-{step}.jsonl"
                log = io.StringIO()
                with contextlib.redirect_stdout(log):
                    EV.main(["cands", "--reports", str(reports), "--weights", str(path), "--out", str(out),
                             "--split", "dev"])
                (records / f"cands-{variant}-s{s}-step{step}.log").write_text(log.getvalue())
                cands.append(f"{variant}:{step}={out}")
            (records / f"meta-{variant}-s{s}.json").write_text(json.dumps(dict(
                seed=s, variant=recorded, reports_sha256=sha(reports), code_sha256=C.code_sha256(),
                code_sha256_at_end=C.code_sha256(), hparams=dict(steps=3000), checkpoints=checkpoints,
                numerics=C.numerics())))
        with contextlib.redirect_stdout(io.StringIO()):
            EV.main(["plus", "--reports", str(reports), "--cands", *cands, "--out", str(records / f"dev-s{s}.json"),
                     "--decisions", str(tmp / f"decisions-s{s}.jsonl")])
    return weights, records, replace(P.PRODUCTION, reports_sha256=sha(reports))


def collect(chain, out: Path, records=None):
    weights, made, pins = chain
    A.cmd_collect(argparse.Namespace(weights=weights, records=records or made, out=out), pins=pins)
    return json.loads(out.read_text())


def test_collect_writes_an_entry_the_freeze_accepts(chain, tmp_path):
    doc = collect(chain, tmp_path / "out.json")
    entry = doc["freeze_arm_A+2018"]
    assert set(entry["seeds"]) == {"0", "1", "2"} and len(doc["checkpoints"]) == 18
    arms = {"A+frozen": dict(status="not_scored", reason="x"), "A+2018": entry, "E": dict(status="cannot_finish", reason="x"),
            "A0": dict(status="pinned"), "M": dict(status="pinned"), "F": dict(status="not_scored", reason="x"),
            "B1": dict(status="pinned", gguf_sha256=FZ.LA.MODELS["qwen"].sha256),
            "B2": dict(status="pinned", gguf_sha256=FZ.LA.MODELS["phi"].sha256)}
    FZ.check_arms(dict(arms=arms), chain[2])
    for s, w in entry["seeds"].items():
        assert w["file"] == FZ.aplus2018_name(w["variant"], s, w["checkpoint"])
        assert w["file_sha256"] == hashlib.sha256((chain[0] / w["file"]).read_bytes()).hexdigest()


@pytest.mark.parametrize("name,change,match", [
    ("cands-v1-s0-step1000.log", lambda t: "0/20\n", "not valid JSON|did not finish"),
    ("cands-v2-s2-step3000.log", lambda t: '{"weights_sha256": "0"}\n', "other weights"),
    ("meta-v2-s1.json", lambda t: t.replace('"seed": 1', '"seed": 2'), "not this seed's"),
    ("meta-v1-s0.json", lambda t: t.replace('"jax": "0.12.1"', '"jax": "0.6.2"'), "other library versions"),
    ("dev-s1.json", lambda t: json.dumps(dict(json.loads(t), grid={})), "48 settings"),
])
def test_collect_refuses_a_broken_chain(chain, tmp_path, name, change, match):
    records = tmp_path / "records"
    records.mkdir()
    for p in chain[1].iterdir():
        (records / p.name).write_text(p.read_text())
    old = (records / name).read_text()
    (records / name).write_text(change(old))
    assert (records / name).read_text() != old
    with pytest.raises(FZ.Refused, match=match):
        collect(chain, tmp_path / "out.json", records)
    assert not (tmp_path / "out.json").exists()


def test_main_reports_a_refusal_as_exit_2(tmp_path, capsys):
    assert A.main(["collect", "--weights", str(tmp_path), "--records", str(tmp_path), "--out", str(tmp_path / "o")]) == 2
    assert "aplus2018 refused" in capsys.readouterr().err
