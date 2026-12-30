"""Test exported scores, the inference-only interface and a bounded NN58 run."""

import json
import os
from pathlib import Path

import pytest

from adj_er_research import adj, evaluate_adj, install_vm, train
from adj_er_research.notes import fixtures
from adj_er_research.pool import Pool
from adj_er_research.vm_head import MIN_STEPS, fit_scalar


@pytest.fixture(scope="module")
def models(tmp_path_factory):
    directory = tmp_path_factory.mktemp("training")
    train.main(
        ["--train", "120", "--dev", "75", "--test", "15", "--output", str(directory)]
    )
    return directory


def test_training_and_paging(models):
    report = json.loads((models / "metrics.json").read_bytes())
    assert report["vm_optimizer_steps"] == 34 * MIN_STEPS
    assert report["test"]["always_all"]["expert_calls"] == 60
    assert report["test_uncandidate_gold_spans"] == 0
    pool = Pool(models, limit=1)
    warm = Pool(models, limit=4)
    for note in fixtures():
        result = pool.read(note["input"], always_all=True)
        assert result["facts"] == warm.read(note["input"], always_all=True)["facts"]
        assert all(len(event["resident"]) <= 1 for event in result["cache_events"])
    assert any(e["event"] == "reload" for e in result["cache_events"])
    with pytest.raises(ValueError):
        Pool(models, limit=0)


def test_nn58_input_and_source_validation(tmp_path):
    with pytest.raises(ValueError):
        fit_scalar([], [], seed=0)
    with pytest.raises(ValueError):
        fit_scalar([float("nan")], [1], seed=0)
    for name in install_vm.SHA256:
        path = tmp_path / name
        path.parent.mkdir(exist_ok=True)
        source = install_vm.find_spec(path.parent.name).origin
        path.write_bytes(Path(source).with_name(path.name).read_bytes())
    install_vm.install(tmp_path)
    path.write_bytes(b"modified")
    with pytest.raises(RuntimeError, match="SHA-256 mismatch"):
        install_vm.install(tmp_path)


def test_threshold_ties_and_missing_values():
    assert train.threshold([3, 2, 2, 1], [True, True, False, False]) == 2
    assert train.threshold([3, 2, 1], [True, False, True]) == 1
    assert train.threshold([3, 2, 1], [False, False, False]) == 3
    with pytest.raises(ValueError):
        train.threshold([], [])
    with pytest.raises(ValueError):
        train.threshold([1], [])


def test_threshold_matches_original_numpy():
    np = pytest.importorskip("numpy")
    rng = np.random.default_rng(58)
    for beta in (1, 2):
        for n in (1, 2, 30, 300, 4000):
            scores = rng.integers(-8, 9, size=n)
            gold = rng.integers(0, 2, size=n)
            order = np.argsort(-scores, kind="stable")
            ranked = scores[order]
            ends = np.r_[np.flatnonzero(np.diff(ranked)), len(ranked) - 1]
            true = np.cumsum(gold[order], dtype=np.int64)[ends]
            f = (1 + beta**2) * true / (beta**2 * gold.sum() + ends + 1)
            actual = train.threshold(scores.tolist(), gold.tolist(), beta=beta)
            assert actual == ranked[ends[int(np.argmax(f))]]


def test_evidence_validation(tmp_path):
    for note in fixtures():
        raw, facts = note["input"].encode(), note["facts"]
        _, observed = adj.compile_case([("intake.txt", raw, facts)])
        assert len(evaluate_adj.cited_facts(raw, facts)) == len(observed)
        for item in observed:
            i, j = item["span"]
            assert raw[i:j] == item["quote"].encode()
    for bad in (dict(facts[0], field="unknown"), dict(facts[0], span=[0, 0])):
        with pytest.raises(ValueError):
            adj.compile_case([("intake.txt", raw, [bad])])
    with pytest.raises(ValueError):
        adj.summarize({"recall": []})
    with pytest.raises(ValueError):
        evaluate_adj.cited_facts(raw, [dict(facts[0], span=[-1, 1])])
    assert evaluate_adj.rates({"tp": 1, "fp": 1, "fn": 3})["recall"] == 0.25
    (tmp_path / "test.jsonl").write_bytes(b"")
    with pytest.raises(ValueError):
        evaluate_adj.evaluate(tmp_path, None, None)


@pytest.mark.skipif(not os.environ.get("ADJ_LANG_CLI"), reason="native ADJ unavailable")
def test_native_evaluation(models, tmp_path):
    path = tmp_path / "metrics.json"
    cli = os.environ["ADJ_LANG_CLI"]
    evaluate_adj.main(
        ["--model-dir", str(models), "--adj-cli", cli, "--output", str(path)]
    )
    report = json.loads(path.read_bytes())
    assert report["notes"] == 15
    assert report["demo_uncached_interpreter_calls"] == 9
    assert report["test_cache"]["unique_interpreter_calls"] > 0
    assert set(report["policies"]) == {"learned", "always_all"}
    batches = adj.demo(models, tmp_path / "demo", Path(cli), [1, 4])
    for a, b in zip(*(batch["requests"] for batch in batches), strict=True):
        assert a["results"] == b["results"]
