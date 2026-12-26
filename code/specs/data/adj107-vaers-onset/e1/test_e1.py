"""Tests for the E1 evaluator. Everything here is made up: no VAERS row is read.

A small fake world is built in a temporary directory -- reports, an exclusion list, an audit,
checkpoints with random weights, a freeze record -- and the real evaluator runs on it. The
LLMs are fakes. Then one thing at a time is broken, and each break must be a refusal that
leaves the test split unclaimed.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import stat
import subprocess
from dataclasses import replace
from pathlib import Path

import e1_freeze as FZ  # first: it puts the experiment's directories on the path
import pytest

# isort: split
import audit
import e1_adjudicate as AD
import e1_arms as AR
import e1_audit
import e1_pins as P
import e1_run as RUN
import e1_score as SC
import groups
import onset as G
import score as S

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
GATE_N = 40          # 40 of 40 clean clears the 0.85 Wilson bound; 20 of 20 does not
N_SHARED = 25


def sha(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


# ---------------------------------------------------------------------------------------
# The fake world.
# ---------------------------------------------------------------------------------------
def make_records() -> list[dict]:
    want = {"train": 90, "dev": 20, "test": 50}
    have = dict.fromkeys(want, 0)
    out, i = [], 0
    while any(have[k] < want[k] for k in want):
        i += 1
        split = groups.split_of(str(i))
        if have[split] >= want[split]:
            continue
        have[split] += 1
        days = 1 + i % 5
        phrase = f"{days} days after"
        text = f"Case {i}. Rash {phrase} the vaccine was given."
        b0 = text.index(phrase)
        labelled = i % 4 != 0
        label = dict(byte_start=b0, byte_end=b0 + len(phrase), lo=days, hi=days, family="days") if labelled else None
        out.append(dict(id=f"{i}#1", group=str(i), split=split, text=text, numdays=None if i % 11 == 0 else days,
                        label=label, reason="labelled" if labelled else "no_phrase", vax_date_span=None,
                        onset_date_span=None, manufacturer=i % 3 == 0, varzos=False))
        if label is not None and out[-1]["numdays"] is None:
            out[-1]["label"], out[-1]["reason"] = None, "no_numdays"
    return out


class FakeLLM:
    """Quotes the phrase when there is one; records every id it was shown."""

    param_count = 7

    def __init__(self):
        self.seen = []
        self.loaded = False

    def preflight(self):
        self.loaded = True

    def load(self):
        self.loaded = True

    def release(self):
        self.loaded = False

    def run(self, rows):
        out = {}
        for rid, shown in rows:
            assert self.loaded
            self.seen.append(rid)
            m = re.search(r"(\d+) days after", shown)
            raw = json.dumps(dict(answer="known", quote=m.group(), days=int(m.group(1))))
            a = S.llm_answer(raw, shown)
            at = shown.encode().find(m.group().encode())
            out[rid] = dict(a, raw=raw, confidence=0.9,
                            cites=[dict(byte_start=at, byte_end=at + len(m.group()), quote=m.group())])
        return out


@pytest.fixture(scope="module")
def checkpoints(tmp_path_factory):
    """Four random taggers: the 'frozen 2019' one and three 'seeds'."""
    import adj107_core as C
    import jax

    d = tmp_path_factory.mktemp("weights")
    out = []
    # the "frozen 2019" file keeps the trainer's own name; the seeds carry 19.21's prefix
    names = ["adj107_s0.step1000.npz"] + [FZ.aplus2018_name("v1", str(s), 1000) for s in range(3)]
    for k, name in enumerate(names):
        p = C.init(jax.random.PRNGKey(k))
        C.save_weights(p, str(d / name))
        out.append(dict(file=name, file_sha256=sha(d / name), weights_sha256=C.weights_sha256(p),
                        variant="v1", checkpoint=1000, tau=0.05))
    return d, out


class World:
    def __init__(self, tmp: Path, checkpoints):
        self.tmp = tmp
        self.weights_dir, ck = checkpoints
        self.records = make_records()
        self.reports = tmp / "reports.jsonl"
        self.reports.write_text("".join(json.dumps(r) + "\n" for r in self.records))
        test = [r for r in self.records if r["split"] == "test"]
        self.excluded_ids = sorted(r["id"] for r in test[:3])
        self.excluded = tmp / "excluded.ids.json"
        self.excluded.write_text(json.dumps(self.excluded_ids))
        self.zip = tmp / "2018VAERSData.zip"
        self.zip.write_bytes(b"not a real zip; only its digest is checked")
        manifest = tmp / "MANIFEST.json"
        manifest.write_text(json.dumps({"zips": {"2018VAERSData.zip": {"sha256": sha(self.zip),
                                                                      "bytes": self.zip.stat().st_size}}}))
        self.pins = P.Pins(
            preregistration="E1-TEST", zip_sha256=sha(self.zip), zip_bytes=self.zip.stat().st_size,
            reports_sha256=sha(self.reports), excluded_sha256=sha(self.excluded), reports_2019_sha256="0" * 64,
            frozen_weights_sha256=ck[0]["weights_sha256"], prompt_bundle=P.PRODUCTION.prompt_bundle,
            code_sha256=P.CODE_SHA256,
            counts=dict(test_rows=len(test), p_all=sum(r["numdays"] is not None for r in test),
                        labels=sum(r["label"] is not None for r in test), excluded_rows=3,
                        excluded_p_all=sum(r["numdays"] is not None for r in test[:3])))
        for d in ("results", "audit_parent", "models"):
            (tmp / d).mkdir()
        self.audit_dir = tmp / "audit_parent" / "audit"
        e1_audit.prepare(self.reports, self.audit_dir, self.pins, GATE_N)
        self.fill_verdicts(["clean"] * GATE_N)
        self.where = RUN.Paths(freeze=tmp / "phase_freeze_2018.json", manifest=manifest,
                               marker=tmp / "results" / "test_read.json", results=tmp / "results" / "test_e1.json",
                               ledger_dir=tmp / "ledger", encoder=tmp / "no-encoder")
        self.freeze = dict(
            preregistration="E1-TEST", zip=dict(sha256=self.pins.zip_sha256, bytes=self.pins.zip_bytes),
            reports_sha256=self.pins.reports_sha256, excluded_sha256=self.pins.excluded_sha256,
            prompt_bundle=self.pins.prompt_bundle, code_sha256=dict(P.CODE_SHA256),
            evaluator_sha256={n: sha(HERE / n) for n in P.EVALUATOR_FILES},
            label_gate=dict(sheet_sha256=sha(self.audit_dir / "round1.txt"),
                            ids_sha256=sha(self.audit_dir / "round1.ids.json"),
                            verdicts_sha256=sha(self.audit_dir / "round1.verdicts.json"),
                            n=GATE_N, clean=GATE_N, partial=0, wrong=0),
            arms={"A+frozen": dict(status="pinned", **ck[0]),
                  "A+2018": dict(status="pinned", seeds={str(s): dict(ck[s + 1]) for s in range(3)}),
                  "E": dict(status="cannot_finish", reason="test world"), "A0": dict(status="pinned"),
                  "M": dict(status="pinned"),
                  "B1": dict(status="pinned", gguf_sha256=AR.LA.MODELS["qwen"].sha256),
                  "B2": dict(status="pinned", gguf_sha256=AR.LA.MODELS["phi"].sha256),
                  "F": dict(status="not_scored", reason="no API approval")})
        self.llms = {}

    def fill_verdicts(self, verdicts):
        p = self.audit_dir / "round1.verdicts.json"
        doc = json.loads(p.read_text())
        doc["reviewer"] = "test"
        doc["verdicts"] = {str(i): v for i, v in enumerate(verdicts, 1)}
        p.write_text(json.dumps(doc))

    def factory(self, arms, weights_dir, models_dir, **encoder):
        real = AR.build_runners(arms, weights_dir, models_dir, **encoder)
        for name in FZ.LLM_ARMS:
            real[name] = self.llms[name] = FakeLLM()
        return real

    def run(self, **kw):
        self.where.freeze.write_text(json.dumps(self.freeze))
        inputs = RUN.Inputs(zip=self.zip, reports=self.reports, excluded=self.excluded, audit_dir=self.audit_dir,
                            weights_dir=self.weights_dir, models_dir=self.tmp / "models",
                            out_private=self.tmp / "run")
        args = dict(pins=self.pins, where=self.where, committed=lambda p: p.read_bytes(),
                    runners_factory=self.factory, n_shared=N_SHARED, gate_n=GATE_N)
        args.update(kw)
        return RUN.evaluate_e1(inputs, **args)

    def refused(self, match, **kw):
        """The run is refused, and the single read is still unused."""
        with pytest.raises(FZ.Refused, match=match):
            self.run(**kw)
        assert not RUN.ledger_file(self.where, self.pins).exists()
        assert not self.where.marker.exists() and not self.where.results.exists()


@pytest.fixture
def world(tmp_path, checkpoints):
    return World(tmp_path, checkpoints)


# ---------------------------------------------------------------------------------------
# The run that passes, and the read that can happen once.
# ---------------------------------------------------------------------------------------
def test_full_run_then_no_second_read(world):
    rep = world.run()
    test = [r for r in world.records if r["split"] == "test"]
    assert RUN.ledger_file(world.where, world.pins).exists() and world.where.marker.exists()
    prim, full = rep["populations"]["primary"], rep["populations"]["with_crossyear_rows"]
    assert full["rows"]["full"] - prim["rows"]["full"] == world.pins.counts["excluded_p_all"]
    assert set(prim["arms"]) == {"A+frozen", "A+2018/s0", "A+2018/s1", "A+2018/s2", "A0", "M", "B1", "B2"}
    assert rep["replay_identical"]["A+frozen"] is True and rep["llm_replay"]["B1"]["identical_completions"] > 0
    c = prim["criteria"]
    assert c["5_against_encoder"]["status"] == "not_evaluated"
    assert c["4_against_local_llms"]["B1"] in ("met", "not_met", "not_evaluated")
    assert rep["arms_not_run"]["E"]["status"] == "cannot_finish" and rep["label_gate"]["passed"] is True
    # only P-all test rows were ever shown to a model
    assert set(world.llms["B1"].seen) - {"0#1"} <= {r["id"] for r in test if r["numdays"] is not None}
    assert not any(x.loaded for x in world.llms.values())
    for scope in prim["arms"]["A0"].values():
        if "bar" in scope:
            assert "span_metrics_p_label" in scope
    assert prim["arms"]["B1"]["confidence_quantiles_shared_400"]["right"]["n"] > 0
    assert (world.tmp / "run" / "adjudication.verdicts.json").exists()
    assert prim["arms"]["A+frozen"]["confidence_quantiles_shared_400"]["right"]["n"] >= 0
    assert prim["truncated_rows"]["full"] == 0
    lo, hi = prim["arms"]["A0"]["full"]["p_all"]["coverage_wilson"]
    assert lo <= prim["arms"]["A0"]["full"]["p_all"]["coverage"] <= hi
    assert prim["arms"]["M"]["full"]["p_all"]["citation_validity"] is None
    for f in ("decisions.B1.jsonl", "decisions.B1.replay.jsonl"):
        first = json.loads((world.tmp / "run" / f).read_text().split("\n")[0])
        assert first["truncated"] is False
    # the committed report is counts and digests: no narrative, no row id
    text = world.where.results.read_text()
    assert "Rash" not in text and not re.search(r"\d+#\d", text)
    assert "days after" not in text
    with pytest.raises(FZ.Refused, match="already been read"):
        world.run()


@pytest.mark.parametrize("which", ["ledger", "marker", "results"])
def test_any_one_record_of_a_read_refuses(world, which):
    p = {"ledger": RUN.ledger_file(world.where, world.pins), "marker": world.where.marker,
         "results": world.where.results}[which]
    p.parent.mkdir(exist_ok=True)
    p.write_text("{}")
    with pytest.raises(FZ.Refused, match="already been read"):
        world.run()
    assert not (world.tmp / "run").exists()


def test_the_claim_syncs_both_records_and_their_directories(world):
    synced = []

    def spy(fd):
        st = os.fstat(fd)
        synced.append((stat.S_ISDIR(st.st_mode), (st.st_dev, st.st_ino)))
        os.fsync(fd)

    world.run(fsync=spy)
    ident = lambda p: (p.stat().st_dev, p.stat().st_ino)  # noqa: E731
    ledger = RUN.ledger_file(world.where, world.pins)
    assert synced == [(False, ident(ledger)),
                      (True, ident(world.where.ledger_dir)), (True, ident(world.where.ledger_dir.parent)),
                      (False, ident(world.where.marker)), (True, ident(world.where.marker.parent))]


@pytest.mark.parametrize("which", ["ledger", "marker"])
def test_a_directory_that_cannot_be_synced_stops_before_the_test_read(world, which):
    target = world.where.ledger_dir if which == "ledger" else world.where.marker.parent

    def failing(fd):
        if target.exists() and os.path.samestat(os.fstat(fd), target.stat()):
            raise OSError(5, "Input/output error")
        os.fsync(fd)

    # wrong counts would be the refusal if any test row had been read first
    pins = replace(world.pins, counts=dict(world.pins.counts, test_rows=0))
    with pytest.raises(FZ.Refused, match="durable.*counts as used"):
        world.run(fsync=failing, pins=pins)
    assert RUN.ledger_file(world.where, world.pins).exists()
    assert not world.where.results.exists() and not list((world.tmp / "run").iterdir())


def test_a_crash_after_the_claim_still_uses_the_read(world):
    class Boom(FakeLLM):
        def run(self, rows):
            if rows[0][0] != "0#1":
                raise RuntimeError("out of memory")
            return super().run(rows)

        def preflight(self):
            self.load()
            self.run([("0#1", "2 days after")])

    def factory(*a, **kw):
        r = world.factory(*a, **kw)
        r["B1"] = Boom()
        return r

    with pytest.raises(RuntimeError):
        world.run(runners_factory=factory)
    assert RUN.ledger_file(world.where, world.pins).exists() and not world.where.results.exists()
    with pytest.raises(FZ.Refused, match="already been read"):
        world.run()


def test_a_failed_preflight_does_not_use_the_read(world):
    def factory(*a, **kw):
        r = world.factory(*a, **kw)

        def fail():
            raise FZ.Refused("llama_cpp is not installed")
        r["B2"].preflight = fail
        return r

    world.refused("llama_cpp", runners_factory=factory)


# ---------------------------------------------------------------------------------------
# Breaks.
# ---------------------------------------------------------------------------------------
def test_missing_freeze(world):
    with pytest.raises(FZ.Refused, match="no freeze record"):
        RUN.evaluate_e1(RUN.Inputs(*[world.tmp] * 7), pins=world.pins, where=world.where)
    assert not world.where.marker.exists()


def test_uncommitted_or_edited_freeze(world):
    world.refused("not committed", committed=lambda p: None)
    world.refused("not committed", committed=lambda p: b"{}")


def test_committed_at_head_reads_git(tmp_path):
    f = tmp_path / "f.json"
    f.write_text("a")
    env = dict(os.environ, GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@t", GIT_COMMITTER_NAME="t",
               GIT_COMMITTER_EMAIL="t@t", GIT_CONFIG_GLOBAL="/dev/null")
    for cmd in (["init", "-q"], ["add", "f.json"], ["commit", "-qm", "c"]):
        subprocess.run(["git", "-C", str(tmp_path), *cmd], check=True, env=env)
    assert FZ.committed_at_head(f) == b"a"
    f.write_text("b")
    assert FZ.committed_at_head(f) == b"a"
    assert FZ.committed_at_head(tmp_path / "nothing.json") is None


@pytest.mark.parametrize("key,value,match", [
    ("preregistration", "E1-OTHER", "pre-registration"),
    ("zip", {"sha256": "0" * 64, "bytes": 1}, "zip entry"),
    ("reports_sha256", "0" * 64, "reports_sha256"),
    ("excluded_sha256", "0" * 64, "exclusion digest"),
    ("prompt_bundle", "0" * 64, "prompt bundle"),
    ("code_sha256", {}, "19.15"),
])
def test_tampered_freeze_values(world, key, value, match):
    world.freeze[key] = value
    world.refused(match)


def test_missing_and_extra_freeze_keys(world):
    del world.freeze["label_gate"]
    world.refused("keys must be exactly")
    world.freeze["label_gate"] = {}
    world.freeze["override"] = True
    world.refused("keys must be exactly")


def test_duplicate_json_key():
    with pytest.raises(FZ.Refused, match="duplicate"):
        FZ.parse_json(b'{"a": 1, "a": 2}', "x")


@pytest.mark.parametrize("attr,match", [("zip", "2018 zip"), ("reports", "reports"), ("excluded", "exclusion list")])
def test_tampered_input_file(world, attr, match):
    getattr(world, attr).write_bytes(getattr(world, attr).read_bytes() + b"\n")
    world.refused(match)


@pytest.mark.parametrize("attr,match", [("zip", "2018 zip"), ("reports", "reports"), ("excluded", "exclusion list")])
def test_missing_input_file(world, attr, match):
    getattr(world, attr).rename(world.tmp / "moved")
    world.refused(match)


def test_changed_carried_over_or_evaluator_code(world):
    bad = dict(P.CODE_SHA256, **{"extractor/dates.py": "0" * 64})
    world.freeze["code_sha256"] = bad
    world.refused("carried-over file", pins=replace(world.pins, code_sha256=bad))
    world.freeze["code_sha256"] = dict(P.CODE_SHA256)
    world.freeze["evaluator_sha256"]["e1_run.py"] = "0" * 64
    world.refused("evaluator file")
    del world.freeze["evaluator_sha256"]["e1_run.py"]
    world.refused("must cover exactly")


def test_prompt_bundle_on_disk_must_match(world):
    world.freeze["prompt_bundle"] = "1" * 64
    world.refused("on disk", pins=replace(world.pins, prompt_bundle="1" * 64))


@pytest.mark.parametrize("name", ["round1.txt", "round1.ids.json", "round1.verdicts.json"])
def test_tampered_or_missing_audit_file(world, name):
    p = world.audit_dir / name
    p.write_bytes(p.read_bytes() + b" ")
    world.refused("label gate file")
    p.unlink()
    world.refused("missing or unreadable")


def refreeze_gate(world):
    g = world.freeze["label_gate"]
    for name, key in (("round1.txt", "sheet_sha256"), ("round1.ids.json", "ids_sha256"),
                      ("round1.verdicts.json", "verdicts_sha256")):
        g[key] = sha(world.audit_dir / name)


def test_a_failed_gate_stops_e1(world):
    world.fill_verdicts(["wrong"] * 8 + ["clean"] * (GATE_N - 8))
    refreeze_gate(world)
    world.freeze["label_gate"].update(clean=GATE_N - 8, wrong=8)
    world.refused("label gate FAILED")


@pytest.mark.parametrize("verdicts,match", [
    (["clean"] * (GATE_N - 1), "exactly items"),
    (["clean"] * (GATE_N + 1), "exactly items"),
    (["clean"] * (GATE_N - 1) + [""], "every verdict"),
])
def test_incomplete_verdicts(world, verdicts, match):
    world.fill_verdicts(verdicts)
    refreeze_gate(world)
    world.refused(match)


def test_frozen_counts_must_match_the_verdicts(world):
    world.freeze["label_gate"].update(clean=GATE_N - 1, partial=1)
    world.refused("frozen counts")


def test_a_hand_picked_audit_sample_is_refused(world):
    ids = json.loads((world.audit_dir / "round1.ids.json").read_text())
    (world.audit_dir / "round1.ids.json").write_text(json.dumps(ids[::-1]))
    refreeze_gate(world)
    world.refused("pre-registered sample")


def test_tampered_checkpoint(world):
    world.freeze["arms"]["A+2018"]["seeds"]["1"]["file_sha256"] = "0" * 64
    world.refused("checkpoint")
    world.freeze["arms"]["A+2018"]["seeds"]["1"].update(
        file_sha256=sha(world.weights_dir / FZ.aplus2018_name("v1", "1", 1000)), weights_sha256="0" * 64)
    world.refused("parameter digest")


@pytest.mark.parametrize("change,match", [
    (lambda a: a.pop("B1"), "arms must list"),
    (lambda a: a.update(A0=dict(status="not_scored", reason="x")), "must be pinned"),
    (lambda a: a["A+frozen"].update(tau=0.1), "16.6"),
    (lambda a: a["A+2018"]["seeds"].pop("2"), "seeds 0, 1 and 2"),
    (lambda a: a["A+2018"]["seeds"].update({"0": {k: v for k, v in a["A+frozen"].items() if k != "status"}}),
     "frozen 2019 model"),
    (lambda a: a["A+2018"]["seeds"]["0"].update(tau=0.06), "48"),
    (lambda a: a["A+2018"]["seeds"]["0"].update(file="adj107_s0.step1000.npz"), "does not match its variant"),
    (lambda a: a["A+2018"]["seeds"]["0"].update(checkpoint=2000), "does not match its variant"),
    (lambda a: a["A+2018"]["seeds"]["0"].update(file="../w1.npz"), "bare .npz"),
    (lambda a: a["B1"].update(gguf_sha256="0" * 64), "GGUF"),
    (lambda a: a.update(F=dict(status="not_scored", reason=" ")), "must be pinned"),
    (lambda a: a.update(F=dict(status="pinned", model="x")), "no runner"),
    (lambda a: a["A+frozen"].update(weights_sha256="0" * 64), "not the frozen 2019 weights"),
])
def test_bad_arms(world, change, match):
    change(world.freeze["arms"])
    with pytest.raises(FZ.Refused, match=match):
        world.run(runners_factory=AR.build_runners if match == "no runner" else world.factory)
    assert not world.where.marker.exists()


def test_a_pinned_encoder_needs_three_seeds_and_its_files(world):
    world.freeze["arms"]["E"] = dict(status="pinned", seeds={})
    world.refused("needs seeds 0, 1 and 2")


def test_a_plus_frozen_not_scored_is_never_met(world):
    world.freeze["arms"]["A+frozen"] = dict(status="not_scored", reason="weights lost")
    c = world.run()["populations"]["primary"]["criteria"]
    assert c["2_transfer_A+frozen"] == "not_evaluated"
    assert c["1_citation_and_replay"]["A+frozen"] == "not_evaluated"
    assert c["4_against_local_llms"]["overall"] == "not_evaluated"


def test_retrained_needs_the_2019_file_and_is_only_a_stand_in(world):
    other = dict(world.freeze["arms"]["A+2018"]["seeds"]["0"], status="pinned")
    world.freeze["arms"]["A+2019-retrained"] = other
    world.refused("only in place of")
    world.freeze["arms"]["A+frozen"] = dict(status="not_scored", reason="weights lost")
    world.refused("--reports-2019")


def test_retrained_that_does_not_reproduce_is_refused(world):
    class Runner:
        def run(self, rows):
            return {i: dict(answer=None, cites=[]) for i, _ in rows}

    inputs = RUN.Inputs(*[world.tmp] * 7, reports_2019=world.reports)
    pins = replace(world.pins, reports_2019_sha256=sha(world.reports), dev_2019_bar=(0.0198, 0.0162))
    with pytest.raises(FZ.Refused, match="no phrase-answerable"):
        RUN.check_retrained(Runner(), inputs, pins)


def test_wrong_counts_after_the_claim_refuse(world):
    with pytest.raises(FZ.Refused, match="test counts"):
        world.run(pins=replace(world.pins, counts=dict(world.pins.counts, excluded_rows=2)))
    assert RUN.ledger_file(world.where, world.pins).exists()


def test_out_private_must_be_new_and_outside_git(world):
    (world.tmp / "run").mkdir()
    world.refused("already exists")


def test_read_split_drops_the_other_splits(world):
    got = FZ.read_split(world.reports, world.pins.reports_sha256, ("train", "dev"))
    assert {r["split"] for r in got} == {"train", "dev"}


def test_exclusion_list_shape(world, tmp_path):
    for bad in ([], ["1#1", "1#1"], {"a": 1}, [1]):
        world.excluded.write_text(json.dumps(bad))
        with pytest.raises(FZ.Refused, match="non-empty list"):
            FZ.load_excluded(world.excluded, replace(world.pins, excluded_sha256=sha(world.excluded)))


def test_encoder_files(tmp_path):
    d = tmp_path / "enc"
    d.mkdir()
    (d / "model.safetensors").write_bytes(b"abc")
    files = {"model.safetensors": (3, hashlib.sha256(b"abc").hexdigest())}
    FZ.verify_encoder_files(d, files)
    (d / "pytorch_model.bin").write_bytes(b"x")
    with pytest.raises(FZ.Refused, match="expected"):
        FZ.verify_encoder_files(d, files)
    (d / "pytorch_model.bin").unlink()
    (d / "model.safetensors").write_bytes(b"abd")
    with pytest.raises(FZ.Refused, match="sha256 mismatch"):
        FZ.verify_encoder_files(d, files)


# ---------------------------------------------------------------------------------------
# Populations, criteria, curves.
# ---------------------------------------------------------------------------------------
def test_shared_400_uses_the_e1_seed():
    assert P.SHARED_400_SEED == "adj107-llm-v1|test-2018"
    rows = [dict(id=f"{i}#1", group=str(i), numdays=1, split="test") for i in range(1000)]
    got = [r["id"] for r in SC.shared_400(rows)]
    import random
    keys = sorted((str(i) for i in range(1000)), key=S._row_key)
    want = random.Random("adj107-llm-v1|test-2018").sample(keys, 400)
    assert got == sorted((f"{k}#1" for k in want), key=S._row_key)
    assert got != [r["id"] for r in S.dev_sample([dict(r, split="test") for r in rows], "test")]


@pytest.mark.parametrize("right,wrong,abstain,want", [
    (98, 0, 2, "met"), (97, 0, 3, "not_met"), (49, 1, 0, "met"), (2444, 50, 0, "not_met"), (0, 0, 5, "not_met"),
    (0, 0, 0, "not_met"),
])
def test_bar_is_exact(right, wrong, abstain, want):
    # 50 of 2494 is 2.0048%: score.tally rounds it to 0.02, the criterion must not
    t = S.tally(["right"] * right + ["wrong"] * wrong + ["abstain"] * abstain)
    assert SC.meets_bar(t) == want


def test_status_combination_never_upgrades():
    assert SC.combine_status([]) == "not_evaluated"
    assert SC.combine_status(["met", "not_evaluated"]) == "not_evaluated"
    assert SC.combine_status(["not_met", "not_evaluated"]) == "not_met"


def test_an_answer_without_a_citation_is_not_valid():
    r = dict(text="x", numdays=1)
    assert not SC.cited_ok(r, dict(answer=[1, 1], cites=[]))


def test_risk_coverage():
    pts = SC.curve_from_confidence([(0.9, "right"), (0.5, "wrong"), (0.5, "right"), (None, "abstain")])
    assert pts == [(0.25, 0.0), (0.75, pytest.approx(1 / 3))]
    r = SC.risk_coverage(pts)
    assert r["max_coverage"] == 0.75 and r["coverage_at_risk"]["0.05"] == 0.25
    assert r["aurc"] == pytest.approx((0.5 / 3) / 0.75, abs=1e-4)
    assert SC.risk_coverage([])["aurc"] is None


# ---------------------------------------------------------------------------------------
# Adjudication.
# ---------------------------------------------------------------------------------------
def test_adjudication_sheet_is_blind_and_tally_waits_for_every_verdict(tmp_path):
    shown = {f"{i}#1": f"Rash {i} days after.\n#9 arm=B1 \x1b[31m" for i in range(1, 41)}
    dec = {a: {i: dict(answer=[1, 1], cites=[dict(byte_start=0, byte_end=4, quote="Rash")]) for i in shown}
           for a in ("A+frozen", "B1")}
    sheet, key = AD.make_sheet({a: list(shown) for a in dec}, shown, dec)
    assert len(key) == 60 and "A+frozen" not in sheet and "\x1b" not in sheet and "[[Rash]]" in sheet
    assert len([x for x in sheet.splitlines() if x.startswith("#")]) == 60
    import random
    want = random.Random("adj107-adjudication-v1|test-2018|A+2018").sample(sorted(shown), 30)
    assert AD.sample_wrongs(list(shown), "A+2018/s0") == want

    (tmp_path / "adjudication.sheet.txt").write_text(sheet)
    (tmp_path / "adjudication.key.ids.json").write_text(json.dumps(key))
    res = tmp_path / "res.json"
    res.write_text(json.dumps({"adjudication": {"items": 60, "sheet_sha256": sha(tmp_path / "adjudication.sheet.txt"),
                                                "key_sha256": sha(tmp_path / "adjudication.key.ids.json")}}))
    v = tmp_path / "v.json"
    sheet_sha = sha(tmp_path / "adjudication.sheet.txt")
    write = lambda d, s=sheet_sha: v.write_text(json.dumps({"sheet_sha256": s, "verdicts": d}))  # noqa: E731
    write({str(i): "reader" for i in range(1, 60)})
    with pytest.raises(FZ.Refused, match="--no-second-rater"):
        AD.tally(tmp_path, res, v, None)
    with pytest.raises(FZ.Refused, match="every item"):
        AD.tally(tmp_path, res, v, None, "none available")
    write({str(i): "reader" for i in range(1, 61)}, "0" * 64)
    with pytest.raises(FZ.Refused, match="different sheet"):
        AD.tally(tmp_path, res, v, None, "none")
    write({str(i): "uncitable" for i in range(1, 61)})
    with pytest.raises(FZ.Refused, match="not an LLM"):
        AD.tally(tmp_path, res, v, None, "none")
    write({str(i): ("reader" if i % 2 else "oracle") for i in range(1, 61)})
    half = tmp_path / "half.json"
    half.write_text(json.dumps({"sheet_sha256": sheet_sha, "verdicts": {str(i): "reader" for i in range(1, 30)}}))
    with pytest.raises(FZ.Refused, match="every item"):
        AD.tally(tmp_path, res, v, half)
    out = AD.tally(tmp_path, res, v, v)
    assert out["kappa"] == 1.0 and sum(sum(x.values()) for x in out["primary_verdicts"].values()) == 60
    (tmp_path / "adjudication.key.ids.json").write_text(json.dumps(key[::-1]))
    with pytest.raises(FZ.Refused, match="arm key"):
        AD.tally(tmp_path, res, v, None, "none")
    assert AD.kappa(["a", "b"], ["b", "a"]) == -1.0


def test_tally_never_overwrites(tmp_path):
    (tmp_path / "adjudication.sheet.txt").write_text("")
    (tmp_path / "adjudication.key.ids.json").write_text("[]")
    sheet, key = sha(tmp_path / "adjudication.sheet.txt"), sha(tmp_path / "adjudication.key.ids.json")
    res, v = tmp_path / "res.json", tmp_path / "v.json"
    res.write_text(json.dumps({"adjudication": {"items": 0, "sheet_sha256": sheet, "key_sha256": key}}))
    v.write_text(json.dumps({"sheet_sha256": sheet, "verdicts": {}}))
    args = ["--dir", str(tmp_path), "--results", str(res), "--verdicts", str(v), "--no-second-rater", "none", "--out"]
    with pytest.raises(SystemExit, match="cannot create"):
        AD.main([*args, str(res)])
    assert "adjudication" in json.loads(res.read_text())
    assert AD.main([*args, str(tmp_path / "counts.json")]) == 0

# ---------------------------------------------------------------------------------------
# Audit preparation.
# ---------------------------------------------------------------------------------------
def test_audit_prepare(world):
    d = world.audit_dir
    train = [r for r in world.records if r["split"] == "train"]
    items = audit.sample_labels(train, GATE_N, 1, set())
    assert (d / "round1.txt").read_text() == FZ.sheet_text(items)
    assert {i.split("#")[0] for i in json.loads((d / "round1.ids.json").read_text())} <= {r["group"] for r in train}
    assert (d / "round1.txt").stat().st_mode & 0o777 == 0o600
    with pytest.raises(FZ.Refused, match="not overwriting"):
        e1_audit.prepare(world.reports, d, world.pins, GATE_N)
    with pytest.raises(FZ.Refused, match="sha256"):
        e1_audit.prepare(world.reports, world.tmp / "other", P.PRODUCTION, GATE_N)
    with pytest.raises(SystemExit, match="git working tree"):
        e1_audit.prepare(world.reports, HERE / "audit", world.pins, GATE_N)


# ---------------------------------------------------------------------------------------
# The pins are the committed values.
# ---------------------------------------------------------------------------------------
def test_pins_match_the_committed_files_and_readme():
    r = ROOT / "results"
    load = lambda p: json.loads((r / p).read_text())  # noqa: E731
    p = P.PRODUCTION
    d18 = load("2018/digests.json")["local_files"]["reports.jsonl"]["sha256"]
    cy = load("2018/crossyear.json")
    man = json.loads((ROOT / "data" / "MANIFEST.json").read_text())["zips"]["2018VAERSData.zip"]
    build = load("2018/build_summary.json")["counts"]
    assert p.reports_sha256 == d18 == cy["input_sha256"]["reports_2018"]
    assert p.reports_2019_sha256 == cy["input_sha256"]["reports_2019"]
    assert p.excluded_sha256 == cy["excluded_ids_file_sha256"]
    assert (p.zip_sha256, p.zip_bytes) == (man["sha256"], man["bytes"])
    assert p.counts == dict(test_rows=build["split_test"], p_all=build["p_all_test"], labels=build["labels_test"],
                            excluded_rows=cy["splits"]["test"]["rows"]["excluded"],
                            excluded_p_all=cy["splits"]["test"]["p_all"]["excluded"])
    assert p.frozen_weights_sha256 == load("2019/train_meta.json")["checkpoints"]["1000"]["weights_sha256"]
    phrase = load("2019/dev_aplus.json")["arms"]["A+"]["full_dev"]["bar"]["phrase"]
    assert p.dev_2019_bar == (phrase["abstain_rate"], phrase["wrong_rate"])
    assert p.prompt_bundle == AR.LA.frozen_bundle()
    for rel, want in p.code_sha256.items():
        assert sha(ROOT / rel) == want, rel
    readme = (ROOT / "README.md").read_text()
    for name, (size, digest) in P.ENCODER_FILES.items():
        assert f"| `{name}` | {size:,} | `{digest}` |" in readme
    assert all((HERE / f).is_file() for f in P.EVALUATOR_FILES)
    assert sorted(P.EVALUATOR_FILES) == sorted(x.name for x in [*HERE.glob("e1_*.py"), *HERE.glob("encoder_*.py")])


def test_a0_runner_matches_the_grammar():
    text = "Rash 2 days after the vaccine."
    got = AR.A0().run([("1#1", text)])["1#1"]
    assert got["answer"] == list(G.a0_answer(text)[:2])


@pytest.mark.parametrize("raw", ['{"answer":"known","quote":"\\ud800","days":1}', "not json", "[" * 100000])
def test_a_hostile_completion_is_an_abstention_not_a_crash(raw):
    d = AR.llm_row(raw, "Rash 1 day after.", None)
    assert d["answer"] is None and d["cites"] == [] and d["why"].startswith("unparseable")
    json.dumps(d, ensure_ascii=False).encode("utf-8")


def test_report_bar_uses_the_exact_criterion():
    rows = [dict(id=f"{i}#1", text="x 1 days after", numdays=1, manufacturer=False, varzos=False,
                 label=dict(byte_start=2, byte_end=14)) for i in range(2494)]
    dec = {r["id"]: dict(answer=[9, 9] if i < 50 else [1, 1], cites=[]) for i, r in enumerate(rows)}
    b = SC.arm_scope(rows, dec, (10, 20))["bar"]["phrase"]
    assert b["wrong_rate"] == 0.02 and b["meets_bar"] is False


def test_retrained_stand_in_is_shown_apart_without_a_verdict(world):
    ck = dict(world.freeze["arms"]["A+2018"]["seeds"]["0"])
    other = dict(world.freeze["arms"]["A+frozen"], **ck)
    world.freeze["arms"]["A+frozen"] = dict(status="not_scored", reason="weights lost")
    world.freeze["arms"]["A+2019-retrained"] = other
    pins = replace(world.pins, reports_2019_sha256=sha(world.reports))
    world.where.freeze.write_text(json.dumps(world.freeze))
    inputs = RUN.Inputs(world.zip, world.reports, world.excluded, world.audit_dir, world.weights_dir,
                        world.tmp / "models", world.tmp / "run", world.reports)
    runner = AR.build_runners({"A+2019-retrained": other}, world.weights_dir, world.tmp)["A+2019-retrained"]
    runner.preflight()
    dev = [r for r in world.records if r["split"] == "dev" and r["numdays"] is not None]
    t = SC.phrase_counts(dev, runner.run([(r["id"], SC.shown_of(r)) for r in dev]))
    answered = t["right"] + t["wrong"]
    if not answered:
        pytest.skip("random weights answered nothing on dev")
    pins = replace(pins, dev_2019_bar=(t["abstain"] / t["n"], t["wrong"] / answered))
    rep = RUN.evaluate_e1(inputs, pins=pins, where=world.where, committed=lambda p: p.read_bytes(),
                          runners_factory=world.factory, n_shared=N_SHARED, gate_n=GATE_N)
    for pop in rep["populations"].values():
        assert "A+2019-retrained" not in pop["arms"]
        assert all("meets_bar" not in b for s in pop["retrained_stand_in"].values() for b in s.get("bar", {}).values())
        assert pop["criteria"]["2_transfer_A+frozen"] == "not_evaluated"


def test_an_llm_row_keeps_what_recomputes_its_confidence(tmp_path):
    raw = '{"answer":"known","quote":"1 day after","days":1}'
    steps = [[1, -0.1]] * len(raw)

    class Recorded(AR.LLM):                      # the model call replaced; no llama_cpp here
        def _complete(self, shown):
            return dict(raw=raw, steps=steps, steps_ok=True, finish_reason="stop", prompt_tokens=3, gen_tokens=4,
                        prompt_s=0.1, wall_s=0.2)

    arm = Recorded("qwen", tmp_path)
    got = arm.run([("1#1", "Rash 1 day after.")])["1#1"]
    assert got["steps"] == steps and got["finish_reason"] == "stop"
    assert S.llm_confidence(got["raw"], got["steps"]) == got["confidence"]


def test_committed_label_audit_passes_the_gate_and_names_the_pinned_reports():
    """results/2018/audit_round1.json holds counts and digests only. Its counts add up, its
    interval and pass flag are what 4.4 computes from them, and it judged the pinned reports."""
    doc = json.loads((FZ.ROOT / "results" / "2018" / "audit_round1.json").read_text(encoding="utf-8"))
    assert doc["n"] == FZ.GATE_N == sum(doc[k] for k in FZ.VERDICTS)
    lo, hi = FZ.audit.wilson(doc["clean"], doc["n"])
    assert doc["clean_wilson95"] == [round(lo, 4), round(hi, 4)]
    assert lo >= FZ.GATE_BOUND
    assert doc["gate_lower_bound_ge_0.85"] is True
    assert doc["reports_sha256"] == P.PRODUCTION.reports_sha256
    for verdict in ("partial", "wrong"):
        assert sum(doc[f"by_family_{verdict}"].values()) == doc[verdict]
        assert sum(doc[f"{verdict}_categories"].values()) == doc[verdict]
