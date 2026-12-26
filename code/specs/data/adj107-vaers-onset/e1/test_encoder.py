"""Tests for arm E (19.13) without torch. Everything here is made up: no VAERS row is read.

The model and tokenizer are a small deterministic fake behind ``encoder_arm.Backend``. It
"trains" by hashing what it is shown, so any difference in batches, rates or order gives
different weights -- which is what the resumption and budget tests need. The real libraries
are exercised only in the cloud (``encoder_arm.py probe``).
"""

from __future__ import annotations

import hashlib
import importlib.util
import itertools
import json
import re
from dataclasses import replace
from functools import partial
from pathlib import Path

import e1_freeze as FZ  # first: it puts the experiment's directories on the path
import pytest

# isort: split
import e1_arms as AR
import e1_pins as P
import e1_run as RUN
import encoder_arm as EA
import evaluate as EV
import numpy as np
from test_e1 import N_SHARED, World, checkpoints, make_records, sha  # noqa: F401  (checkpoints is a fixture)


class Fake:
    """Words are tokens; [CLS] and [SEP] are special. Digits and "days after" score high."""

    def __init__(self, model_dir, seed, seen=None):
        self.state, self.steps = f"seed{seed}", 0
        self.words: dict[int, str] = {}
        self.seen = [] if seen is None else seen

    def encode(self, text):
        self.seen.append(text)
        ids, offsets = [1], [(0, 0)]
        for m in re.finditer(r"\s*\S+", text):
            word = m.group().strip()
            i = 10 + int(hashlib.sha256(word.encode()).hexdigest()[:6], 16)
            self.words[i] = word
            ids.append(i)
            offsets.append(m.span())
        ids.append(2)
        offsets.append((0, 0))
        return ids, offsets, [True, *[False] * (len(ids) - 2), True]

    def probabilities(self, ids):
        return [0.9 if (w := self.words.get(i, "")).isdigit() or w in ("days", "after") else 0.01 for i in ids]

    def _mix(self, *parts):
        self.state = hashlib.sha256(json.dumps([self.state, *parts]).encode()).hexdigest()

    def train_step(self, batch_ids, batch_labels, lr):
        self._mix(batch_ids, batch_labels, lr)
        self.steps += 1
        return 0.5

    def save_weights(self, path):
        Path(path).write_text(self.state)

    def load_weights(self, path):
        self.state = Path(path).read_text()

    def save_state(self, path):
        Path(path).write_text(json.dumps([self.state, self.steps]))

    def load_state(self, path):
        self.state, self.steps = json.loads(Path(path).read_text())

    def param_count(self):
        return 11

    def environment(self):
        return {"fake": "1"}


def fake_encoder_dir(root: Path) -> tuple[Path, dict]:
    d = root / "encoder"
    d.mkdir()
    (d / "model.safetensors").write_bytes(b"not a model")
    return d, {"model.safetensors": (11, sha(d / "model.safetensors"))}


def records() -> list[dict]:
    out = make_records()
    for k, r in enumerate(x for x in out if x["split"] == "train" and x["label"] is None and x["numdays"] is not None):
        if k % 2 == 0:
            r["reason"] = "none_agree"
    for r in out:
        r["text"] += {"train": " TRAINMARK", "dev": " DEVMARK", "test": " TESTMARK"}[r["split"]]
    return out


class Bench:
    def __init__(self, tmp: Path):
        self.tmp = tmp
        self.records = records()
        self.reports = tmp / "reports.jsonl"
        self.reports.write_text("".join(json.dumps(r) + "\n" for r in self.records))
        self.model_dir, files = fake_encoder_dir(tmp)
        self.pins = replace(P.PRODUCTION, reports_sha256=sha(self.reports), encoder_files=files)
        self.seen: list[str] = []
        self.make = partial(Fake, seen=self.seen)

    def cmd(self, *argv, **kw):
        a = EA.parser().parse_args([str(x) for x in argv])
        fn = getattr(EA, f"cmd_{a.cmd}")
        if a.cmd in ("train", "tag"):
            kw.setdefault("make", self.make)
        return fn(a, pins=self.pins, **kw)

    def train(self, run, *extra, **kw):
        return self.cmd("train", "--reports", self.reports, "--model-dir", self.model_dir, "--run", self.tmp / run,
                        *extra, **kw)

    def tag(self, run, *extra, **kw):
        return self.cmd("tag", "--reports", self.reports, "--model-dir", self.model_dir, "--run", self.tmp / run, *extra, **kw)

    def select(self, seed, out, *runs):
        return self.cmd("select", "--reports", self.reports, "--seed", seed, "--out", self.tmp / out,
                        "--runs", *[self.tmp / r for r in runs])


def ticking():
    """A clock that advances one second per look."""
    return partial(next, itertools.count())


@pytest.fixture
def bench(tmp_path):
    return Bench(tmp_path)


@pytest.fixture(scope="module")
def budget(tmp_path_factory):
    """The whole five-run budget, once."""
    b = Bench(tmp_path_factory.mktemp("budget"))
    for name, lr in (("a", "2e-5"), ("b", "3e-5"), ("c", "5e-5")):
        assert b.train(name, "--seed", 0, "--lr", lr) == 0
        assert b.tag(name) == 0
    b.select(0, "s0.json", "a", "b", "c")
    for name, seed in (("d", 1), ("e", 2)):
        assert b.train(name, "--seed", seed, "--selection", b.tmp / "s0.json") == 0
        assert b.tag(name) == 0
        b.select(seed, f"s{seed}.json", name)
    b.cmd("collect", "--runs", *[b.tmp / r for r in "abcde"], "--selections",
          *[b.tmp / f"s{i}.json" for i in range(3)], "--out", b.tmp / "out.json")
    return b


# ---------------------------------------------------------------------------------------
# Bytes, targets, batches, schedule.
# ---------------------------------------------------------------------------------------
def test_byte_offsets_and_targets():
    text = "é 2 days after"
    assert EA.byte_offsets(text, [(0, 1), (1, 3), (3, 8)]) == [(0, 2), (2, 4), (4, 9)]
    with pytest.raises(ValueError, match="offset"):
        EA.byte_offsets(text, [(0, 99)])
    raw = text.encode()
    spans = [(0, 0), (0, 2), (2, 4), (4, 9), (9, 15), (0, 0)]
    special = [True, False, False, False, False, True]
    assert EA.targets(raw, spans, special, label=(3, 9)) == [-1, 0, 1, 2, 0, -1]
    assert EA.targets(raw, spans, special, mask=[(3, 9)]) == [-1, 0, -1, -1, 0, -1]
    assert EA.targets(raw, spans, special) == [-1, 0, 0, 0, 0, -1]
    assert not EA.overlaps(raw, (2, 3), (0, 15))          # whitespace alone is no overlap


def test_pools_and_mask_match_arm_a():
    C = pytest.importorskip("adj107_core")
    for label, numdays, reason in itertools.product((None, {}), (None, 1), ("none_agree", "no_phrase", "several_agree")):
        r = dict(label=label, numdays=numdays, reason=reason)
        assert EA.pool_of(r) == C.pool_of(r)
    for text in ("é rash 2 days after the vaccine; seen for 3 days.", "nothing", "onset 2 weeks after shot"):
        assert EA.neg_mask_spans(text) == C.neg_mask_spans(text)


def test_lr_matches_the_optax_schedule_of_arm_a():
    optax = pytest.importorskip("optax")
    sched = optax.warmup_cosine_decay_schedule(0.0, 3e-5, EA.WARMUP, EA.STEPS, 3e-5 * EA.FINAL_FRAC)
    for i in (0, 1, 100, 199, 200, 201, 1100, 1999):
        assert EA.lr_at(i, 3e-5) == pytest.approx(float(sched(i)), rel=1e-5, abs=1e-12)


def test_examples_use_the_shown_text_and_train_rows_only(tmp_path):
    fake = Fake(tmp_path, 0)
    long = "x " * 1100 + "2 days after"
    at = long.index("2 days after")
    rows = [dict(split="train", text=long, numdays=2, reason="labelled", label=dict(byte_start=at, byte_end=at + 12)),
            dict(split="train", text=long, numdays=2, reason="no_phrase", label=None),
            dict(split="train", text="Patient developed a rash 2 days after the vaccine was given.", numdays=9, reason="none_agree", label=None),
            dict(split="train", text="skip me", numdays=None, reason="no_numdays", label=None)]
    pools = EA.build_examples(rows, fake)
    assert [len(pools[k]) for k in ("pos", "neg", "bg")] == [0, 1, 1]      # the label past the cut is left out
    assert len(pools["bg"][0].ids) == 1000 + 2 and -1 in pools["neg"][0].labels[1:-1]
    with pytest.raises(ValueError, match="train split only"):
        EA.build_examples([dict(rows[1], split="dev")], fake)


def test_batch_mix():
    pools = {k: [EA.Example([i], [0]) for i in range(base, base + n)] for k, base, n in
             (("pos", 0, 3), ("neg", 100, 3), ("bg", 200, 5))}
    batch = EA.draw_batch(np.random.default_rng(0), pools)
    assert len(batch) == 16
    assert all(x.ids[0] < 100 for x in batch[:8]) and all(100 <= x.ids[0] < 200 for x in batch[8:13])
    again = EA.draw_batch(np.random.default_rng(0), pools)
    assert batch == again


def test_byte_mass_means_covering_tokens_and_refuses_non_probabilities(tmp_path):
    class Two(Fake):
        def encode(self, text):
            return [1, 5, 6], [(0, 0), (0, 2), (1, 2)], [True, False, False]

        def probabilities(self, ids):
            return [0.99, 0.2, 0.6]

    np.testing.assert_allclose(EA.byte_mass(Two(tmp_path, 0), "abc"), [0.2, 0.4, 0.0])
    assert EA.byte_mass(Two(tmp_path, 0), "").shape == (0,)

    class Nan(Two):
        def probabilities(self, ids):
            return [0.0, float("nan"), 0.1]

    with pytest.raises(ValueError, match="probability"):
        EA.byte_mass(Nan(tmp_path, 0), "abc")


def metrics(abstain, phrase_wrong, p_all_wrong):
    return dict(p_all=dict(wrong_rate=p_all_wrong), bar=dict(phrase=dict(abstain_rate=abstain, wrong_rate=phrase_wrong)))


def test_selection_tiers_and_ties():
    g = {(2e-5, 500, 0.5): metrics(0.01, 0.01, 0.2), (3e-5, 500, 0.5): metrics(0.01, 0.01, 0.1),
         (5e-5, 500, 0.5): metrics(0.05, 0.0, 0.0)}
    assert EA.select_encoder(g) == ((3e-5, 500, 0.5), "both")
    g = {k: metrics(0.0, 0.5, 0.2) for k in [(5e-5, 500, 0.05), (2e-5, 2000, 0.05), (2e-5, 1000, 0.9), (2e-5, 1000, 0.1)]}
    assert EA.select_encoder(g) == ((2e-5, 1000, 0.1), "abstention")   # lr, then checkpoint, then tau
    g = {(2e-5, 500, 0.5): metrics(0.5, 0.0, 0.0), (3e-5, 500, 0.5): metrics(0.4, 0.9, 0.9)}
    assert EA.select_encoder(g) == ((3e-5, 500, 0.5), "none")
    # the same tiers as arm A's rule
    a = {("v1", 500, 0.5): metrics(0.01, 0.3, 0.2), ("v2", 500, 0.5): metrics(0.01, 0.1, 0.4)}
    e = {(2e-5, 500, 0.5): a[("v1", 500, 0.5)], (3e-5, 500, 0.5): a[("v2", 500, 0.5)]}
    assert EV.select_plus(a)[1] == EA.select_encoder(e)[1] == "abstention"
    assert EV.select_plus(a)[0][0] == "v2" and EA.select_encoder(e)[0][0] == 3e-5


# ---------------------------------------------------------------------------------------
# The budget, resumption, and what is never read.
# ---------------------------------------------------------------------------------------
def test_budget_end_to_end_is_counts_only_and_never_sees_test(budget):
    out = json.loads((budget.tmp / "out.json").read_text())
    assert [r["seed"] for r in out["runs"]] == [0, 0, 0, 1, 2]
    s0 = out["selections"]["0"]
    assert s0["settings"] == 72 and out["selections"]["1"]["settings"] == 24
    seeds = out["freeze_arm_E"]["seeds"]
    assert set(seeds) == {"0", "1", "2"} and len({w["lr"] for w in seeds.values()}) == 1
    assert len({w["file_sha256"] for w in seeds.values()}) == 3
    FZ._encoder_arm(out["freeze_arm_E"])
    text = (budget.tmp / "out.json").read_text() + (budget.tmp / "s0.json").read_text()
    assert "MARK" not in text and "Rash" not in text and not re.search(r"\d+#\d", text)
    assert any("TRAINMARK" in t for t in budget.seen) and any("DEVMARK" in t for t in budget.seen)
    assert not any("TESTMARK" in t for t in budget.seen)
    assert (budget.tmp / "a" / "dev-tags-step500.jsonl").stat().st_mode & 0o777 == 0o600
    with pytest.raises(FZ.Refused, match="cannot create"):
        budget.select(1, "s1.json", "d")


def test_budget_refusals(budget):
    with pytest.raises(FZ.Refused, match="three learning rates"):
        budget.select(0, "x.json", "a", "b")
    with pytest.raises(FZ.Refused, match="seed being selected"):
        budget.select(1, "x.json", "a")
    with pytest.raises(FZ.Refused, match="seed-0 selection"):
        budget.train("x", "--seed", 1, "--selection", budget.tmp / "s1.json")
    with pytest.raises(FZ.Refused, match="five runs"):
        budget.cmd("collect", "--runs", *[budget.tmp / r for r in "abcd"], "--selections",
                   *[budget.tmp / f"s{i}.json" for i in range(3)], "--out", budget.tmp / "y.json")


@pytest.mark.parametrize("extra,match", [
    (("--seed", 3, "--lr", "2e-5"), "--seed"), (("--seed", 0, "--lr", "4e-5"), "seed 0 takes"),
    (("--seed", 0), "seed 0 takes"), (("--seed", 1, "--lr", "2e-5"), "from --selection"),
])
def test_no_run_outside_the_budget(bench, extra, match):
    with pytest.raises(FZ.Refused, match=match):
        bench.train("r", *extra)


def test_a_paused_and_resumed_run_equals_an_unbroken_one(bench):
    assert bench.train("whole", "--seed", 0, "--lr", "2e-5") == 0
    codes = []
    while not codes or codes[-1] == EA.PAUSED:
        codes.append(bench.train("parts", "--seed", 0, "--lr", "2e-5", "--max-minutes", 11, clock=ticking()))
        assert len(codes) < 20
    assert codes[-1] == 0 and len(codes) > 2
    whole, parts = (json.loads((bench.tmp / r / "run.json").read_text()) for r in ("whole", "parts"))
    assert whole["checkpoints"] == parts["checkpoints"] and whole["batches_sha256"] == parts["batches_sha256"]
    assert parts["resumes"] == len(codes) - 1
    assert not list((bench.tmp / "parts").glob("state-*"))        # a finished run keeps no training state
    assert bench.train("parts", "--seed", 0, "--lr", "2e-5") == 0      # complete: nothing to do


def test_resume_refuses_another_run_or_a_changed_state(bench):
    assert bench.train("r", "--seed", 0, "--lr", "2e-5", "--max-minutes", 2, clock=ticking()) == EA.PAUSED
    assert len(list((bench.tmp / "r").glob("state-*"))) == 1
    with pytest.raises(FZ.Refused, match="another run"):
        bench.train("r", "--seed", 0, "--lr", "3e-5")
    next((bench.tmp / "r").glob("state-*")).write_text("changed")
    with pytest.raises(FZ.Refused, match="does not match"):
        bench.train("r", "--seed", 0, "--lr", "2e-5")


def test_inputs_are_checked_before_training(bench):
    (bench.tmp / "junk").mkdir()
    (bench.tmp / "junk" / "f").write_text("x")
    with pytest.raises(FZ.Refused, match="not empty"):
        bench.train("junk", "--seed", 0, "--lr", "2e-5")
    with pytest.raises(SystemExit, match="git working tree"):
        bench.cmd("train", "--reports", bench.reports, "--model-dir", bench.model_dir, "--run",
                  Path(__file__).parent / "run", "--seed", 0, "--lr", "2e-5")
    bench.reports.write_bytes(bench.reports.read_bytes() + b"\n")
    with pytest.raises(FZ.Refused, match="reports"):
        bench.train("r", "--seed", 0, "--lr", "2e-5")
    (bench.model_dir / "pytorch_model.bin").write_bytes(b"x")
    with pytest.raises(FZ.Refused, match="expected"):
        bench.train("r", "--seed", 0, "--lr", "2e-5")


def test_tagging_resumes_and_refuses_a_tampered_checkpoint(bench):
    assert bench.train("r", "--seed", 0, "--lr", "2e-5") == 0
    assert bench.tag("r", "--max-minutes", 0.1, clock=ticking()) == EA.PAUSED
    f = bench.tmp / "r" / "dev-tags-step500.jsonl"
    f.write_bytes(f.read_bytes() + b'{"id": "half')
    assert bench.tag("r") == 0
    lines = f.read_text().split("\n")[1:-1]
    assert [json.loads(x)["id"] for x in lines] == [r["id"] for r in EA.dev_rows(bench.reports, bench.pins)]
    ck = next((bench.tmp / "r").glob("e-s0-*step500.safetensors"))
    ck.write_text("other")
    with pytest.raises(FZ.Refused, match="digest differs"):
        bench.tag("r")


def test_a_stale_selection_cannot_set_the_rate(budget, tmp_path):
    sel = json.loads((budget.tmp / "s0.json").read_text())
    for key, value in (("code_sha256", {}), ("reports_sha256", "0" * 64), ("settings", 24)):
        (tmp_path / f"{key}.json").write_text(json.dumps(dict(sel, **{key: value})))
        with pytest.raises(FZ.Refused, match="selection"):
            budget.train(f"stale-{key}", "--seed", 1, "--selection", tmp_path / f"{key}.json")


def test_tagging_on_another_machine_is_refused(bench):
    assert bench.train("r", "--seed", 0, "--lr", "2e-5") == 0

    class Other(Fake):
        def environment(self):
            return {"fake": "2"}

    with pytest.raises(FZ.Refused, match="differ from the ones"):
        bench.tag("r", make=Other)


def test_the_preflight_input_is_long_and_multibyte():
    raw = AR.SYNTHETIC_LONG.encode("utf-8")
    assert 1900 <= len(raw) <= 2000 and len(raw) > len(AR.SYNTHETIC_LONG) and "\u2028" in AR.SYNTHETIC_LONG


def test_untagged_runs_cannot_be_selected(bench):
    for name, lr in (("a", "2e-5"), ("b", "3e-5"), ("c", "5e-5")):
        bench.train(name, "--seed", 0, "--lr", lr)
    with pytest.raises(FZ.Refused, match="not tagged"):
        bench.select(0, "s.json", "a", "b", "c")


@pytest.mark.skipif(importlib.util.find_spec("torch") is not None, reason="torch is installed")
def test_the_real_backend_refuses_without_its_pinned_libraries(tmp_path):
    with pytest.raises(FZ.Refused, match="is not installed"):
        EA.torch_backend(tmp_path, 0)


# ---------------------------------------------------------------------------------------
# E in the evaluator.
# ---------------------------------------------------------------------------------------
@pytest.fixture
def world(tmp_path, checkpoints):  # noqa: F811
    w = World(tmp_path, checkpoints)
    w.where = replace(w.where, encoder=(made := fake_encoder_dir(tmp_path))[0])
    w.pins = replace(w.pins, encoder_files=made[1])
    seeds = {}
    for s in range(3):
        f = w.weights_dir / EA.ckpt_name(s, 3e-5, 1000)
        f.write_text(f"weights {s}")
        seeds[str(s)] = dict(file=f.name, file_sha256=sha(f), lr=3e-5, checkpoint=1000, tau=0.05)
    w.freeze["arms"]["E"] = dict(status="pinned", seeds=seeds)
    return w


def factory_with(world, make):
    def factory(arms, weights_dir, models_dir, **encoder):
        return world.factory(arms, weights_dir, models_dir, make_encoder=make, **encoder)
    return factory


def test_the_evaluator_runs_a_pinned_encoder(world):
    rep = world.run(runners_factory=factory_with(world, Fake))
    prim = rep["populations"]["primary"]
    assert {f"E/s{i}" for i in range(3)} <= set(prim["arms"])
    assert prim["criteria"]["5_against_encoder"]["status"] in ("met", "not_met")
    assert rep["replay_identical"]["E/s0"] is True and rep["cost"]["E/s0"]["parameters"] == 11
    assert prim["arms"]["E/s0"]["full"]["p_all"]["citation_validity"] == 1.0
    assert prim["arms"]["E/s0"]["risk_coverage_shared_400"]["max_coverage"] > 0
    assert N_SHARED == 25


def test_an_encoder_that_cannot_load_does_not_use_the_read(world):
    def broken(model_dir, seed):
        raise ImportError("no torch")

    world.refused("arm E cannot run", runners_factory=factory_with(world, broken))


def test_a_changed_encoder_checkpoint_does_not_use_the_read(world):
    f = world.weights_dir / EA.ckpt_name(1, 3e-5, 1000)
    f.write_text("other")
    world.refused("checkpoint e-s1", runners_factory=factory_with(world, Fake))
    f.write_text("weights 1")


@pytest.mark.parametrize("change,match", [
    (lambda s: s.pop("2"), "seeds 0, 1 and 2"),
    (lambda s: s["0"].update(tau=0.06), "budget"),
    (lambda s: s["0"].update(lr=4e-5), "budget"),
    (lambda s: s["0"].update(checkpoint=3000), "budget"),
    (lambda s: s["0"].update(lr=2e-5, file=EA.ckpt_name(0, 2e-5, 1000)), "one learning rate"),
    (lambda s: s["0"].update(file="../e.safetensors"), "bare .safetensors"),
    (lambda s: s["0"].update(file="e.npz"), "bare .safetensors"),
    (lambda s: s["0"].update(checkpoint=500), "does not match"),
    (lambda s: (s["0"].update(file=s["1"]["file"]), s["1"].update(file=EA.ckpt_name(0, 3e-5, 1000))), "does not match"),
    (lambda s: s["0"].update(file_sha256="0"), "sha256 hex"),
    (lambda s: s["0"].update(extra=1), "need exactly"),
    (lambda s: s["1"].update(file_sha256=s["0"]["file_sha256"]), "same weights"),
])
def test_bad_encoder_entries(world, change, match):
    change(world.freeze["arms"]["E"]["seeds"])
    world.refused(match, runners_factory=factory_with(world, Fake))


def test_pinned_e_needs_the_encoder_directory(world):
    with pytest.raises(FZ.Refused, match="needs the encoder directory"):
        AR.build_runners(world.freeze["arms"], world.weights_dir, world.tmp)
    assert RUN.ledger_file(world.where, world.pins).exists() is False
