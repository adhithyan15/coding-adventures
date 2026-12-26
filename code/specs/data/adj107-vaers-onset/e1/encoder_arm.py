"""encoder_arm.py -- arm E: a pretrained encoder that tags the same onset labels (README 19.13).

THE IDEA
--------
Arm A reads bytes with a small model trained from scratch. Arm E asks: what does a large
*pretrained* encoder (ModernBERT-base, 149 M parameters) buy on the same job? Everything else
is held still: the same labels, train split, neg-phrase mask and 2,000-byte cut; the same
candidate phrases from the grammar; the same date-reader fallback and clash rule. Only the
thing that scores a byte changes::

    shown narrative --tokenizer--> tokens (with offsets) --encoder + head--> P(O, B, I) per token
    P(B) + P(I) of a token --spread over the bytes it covers--> a mass per byte
    grammar candidate phrase --mean mass of its bytes--> score --tau--> answer or abstain

This module holds everything that needs no model: targets, batches, the learning-rate
schedule, byte masses, the resumable training loop, dev tagging and dev selection. The model
and tokenizer sit behind the ``Backend`` interface below; ``encoder_torch.py`` is the real
one (imported only at the program boundary), and the tests pass a small fake.

THE TEST SPLIT IS NEVER USED HERE
---------------------------------
Every read of ``reports.jsonl`` goes through ``e1_freeze.read_split`` with the pinned digest
and names exactly one split, ``train`` or ``dev``; a row of another split is dropped as soon
as its split is seen. Only the evaluator (``e1_run.py``) reads test, after the freeze.

THE BUDGET (19.13): five runs, nothing else
-------------------------------------------
::

    train --seed 0 --lr 2e-5 | 3e-5 | 5e-5     then tag each, then  select --seed 0  (72 settings)
    train --seed 1|2 --selection seed0.json    then tag,      then  select --seed 1|2 (24 each)

A long run is split into *chunks* (``--max-minutes``): the run saves its state and exits with
status 75, and the same command continues it. Batches are redrawn from the seed, so a
continued run sees exactly the batches it would have seen.

Commands (each path that holds per-report data or weights must be outside every git tree)::

    python3 -I e1/encoder_arm.py probe  --model-dir M --work DIR
    python3 -I e1/encoder_arm.py train  --reports R --model-dir M --run RUN --seed 0 --lr 2e-5
    python3 -I e1/encoder_arm.py tag    --reports R --model-dir M --run RUN
    python3 -I e1/encoder_arm.py select --reports R --seed 0 --runs RUN_A RUN_B RUN_C --out SEL0.json
    python3 -I e1/encoder_arm.py collect --runs R1 R2 R3 R4 R5 --selections S0 S1 S2 --out OUT.json
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import platform
import resource
import sys
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Protocol

sys.path.insert(0, str(Path(__file__).resolve().parent))  # python -I does not add the script's directory

import e1_freeze as FZ  # first: it puts builder/, extractor/ and arms/ on the path

# isort: split
import dates as D
import e1_pins as P
import evaluate as EV
import numpy as np
import onset as G
import paths
import score as S

HERE = Path(__file__).resolve().parent

# 19.13, fixed. None of these is a command-line option.
LRS = (2e-5, 3e-5, 5e-5)
SEEDS = (0, 1, 2)
STEPS = 2000
CKPTS = (500, 1000, 2000)
TAUS = EV.TAUS15
MIX = dict(pos=8, neg=5, any=3)
WARMUP, FINAL_FRAC = 200, 0.05
O_LABEL, B_LABEL, I_LABEL, IGNORE = 0, 1, 2, -1
SAVE_EVERY = 100                # crash protection between checkpoints; not a model setting
MAX_TOKENS = 8192
PAUSED = 75                     # exit status: the chunk's time ran out; run the same command again
TAG_HEADER = "header"


class Backend(Protocol):
    """What this module needs from a model and its tokenizer, and nothing more."""

    def encode(self, text: str) -> tuple[list[int], list[tuple[int, int]], list[bool]]:
        """(token ids, CHARACTER offsets into ``text``, is-special flags)."""

    def probabilities(self, ids: list[int]) -> list[float]:
        """P(B) + P(I) of each token of one sequence."""

    def train_step(self, batch_ids: list[list[int]], batch_labels: list[list[int]], lr: float) -> float:
        """One optimiser step; labels -1 are ignored. Returns the loss."""

    def save_weights(self, path: Path) -> None: ...

    def load_weights(self, path: Path) -> None: ...

    def save_state(self, path: Path) -> None:
        """Weights and optimiser state, enough to continue bit for bit."""

    def load_state(self, path: Path) -> None: ...

    def param_count(self) -> int: ...

    def environment(self) -> dict: ...


def torch_backend(model_dir: Path, seed: int) -> Backend:
    """The real backend. Imported here so that nothing else needs torch."""
    import encoder_torch

    return encoder_torch.TorchBackend(model_dir, seed)


# ---------------------------------------------------------------------------------------
# Bytes and tokens.
# ---------------------------------------------------------------------------------------
def byte_offsets(text: str, offsets: list[tuple[int, int]]) -> list[tuple[int, int]]:
    """The tokenizer's character offsets as UTF-8 byte offsets::

        text "é 2"   chars 0 1 2     byte offset of char i = sum of the widths before it: 0 2 3 4
    """
    at = [0]
    for ch in text:
        at.append(at[-1] + len(ch.encode("utf-8")))
    for a, b in offsets:
        if not 0 <= a <= b <= len(text):
            raise ValueError("tokenizer offset outside the text")
    return [(at[a], at[b]) for a, b in offsets]


def overlaps(raw: bytes, token: tuple[int, int], span: tuple[int, int]) -> bool:
    """True if the token and the span share a byte that is not ASCII whitespace."""
    a, b = max(token[0], span[0]), min(token[1], span[1])
    return a < b and not raw[a:b].isspace()


def targets(raw: bytes, spans: list[tuple[int, int]], special: list[bool], *, label=None, mask=()) -> list[int]:
    """One row's per-token targets (19.13)::

        pos row   first token sharing a non-whitespace byte with the label: B; the others: I
        neg row   tokens sharing one with a context-passing phrase: ignored
        bg row    all O
        special tokens: ignored
    """
    out, started = [], False
    for tok, sp in zip(spans, special, strict=True):
        if sp:
            out.append(IGNORE)
        elif label is not None and overlaps(raw, tok, label):
            out.append(I_LABEL if started else B_LABEL)
            started = True
        elif any(overlaps(raw, tok, m) for m in mask):
            out.append(IGNORE)
        else:
            out.append(O_LABEL)
    return out


def pool_of(r: dict) -> str | None:
    """12.1's pools. The same rule as ``adj107_core.pool_of``, which cannot be imported here
    because that module needs JAX; a test compares the two."""
    if r["label"] is not None:
        return "pos"
    if r["numdays"] is None:
        return None
    return {"none_agree": "neg", "no_phrase": "bg"}.get(r["reason"])


def neg_mask_spans(text: str) -> list[tuple[int, int]]:
    """14.1's mask, as ``adj107_core.neg_mask_spans`` (same note): the byte spans of the
    phrases of the whole narrative that pass the context filter."""
    out = []
    for ph in G.phrases(text) or []:
        if ph.context:
            b0 = len(text[: ph.start].encode("utf-8"))
            out.append((b0, b0 + len(text[ph.start: ph.end].encode("utf-8"))))
    return out


@dataclass(frozen=True)
class Example:
    ids: list[int]
    labels: list[int]


def encode_checked(backend: Backend, text: str):
    ids, offsets, special = backend.encode(text)
    if not (len(ids) == len(offsets) == len(special)) or not 0 < len(ids) <= MAX_TOKENS:
        raise ValueError(f"tokenizer returned {len(ids)} tokens; need 1 to {MAX_TOKENS}, one offset and flag each")
    return ids, byte_offsets(text, offsets), special


def build_examples(records: list[dict], backend: Backend) -> dict[str, list[Example]]:
    """The three pools from TRAIN rows. One example is one row's shown text (6.2a)."""
    pools: dict[str, list[Example]] = {"pos": [], "neg": [], "bg": []}
    for r in records:
        if r["split"] != "train":
            raise ValueError("build_examples is for the train split only")
        pool = pool_of(r)
        if pool is None:
            continue
        shown = S.truncate(r["text"])[0]
        raw = shown.encode("utf-8")
        label = None
        if pool == "pos":
            label = (r["label"]["byte_start"], r["label"]["byte_end"])
            if label[1] > len(raw):
                continue                        # the label is not wholly inside the shown text
        ids, spans, special = encode_checked(backend, shown)
        mask = neg_mask_spans(r["text"]) if pool == "neg" else []
        pools[pool].append(Example(ids, targets(raw, spans, special, label=label, mask=mask)))
    return pools


def draw_batch(rng: np.random.Generator, pools: dict[str, list[Example]]) -> list[Example]:
    """8 pos, 5 neg and 3 from all pooled rows (so in proportion to pool size), with replacement."""
    batch = []
    for pool in ("pos", "neg"):
        batch += [pools[pool][i] for i in rng.integers(0, len(pools[pool]), MIX[pool])]
    every = pools["pos"] + pools["neg"] + pools["bg"]
    return batch + [every[i] for i in rng.integers(0, len(every), MIX["any"])]


def lr_at(i: int, lr: float, steps: int = STEPS, warmup: int = WARMUP) -> float:
    """The rate of step ``i`` (from 0): a linear warmup from 0, then cosine decay to 5% -- the
    same curve as arm A's ``optax.warmup_cosine_decay_schedule`` (a test compares them)."""
    if i < warmup:
        return lr * i / warmup
    t = min(i - warmup, steps - warmup) / (steps - warmup)
    return lr * ((1 - FINAL_FRAC) * 0.5 * (1 + math.cos(math.pi * t)) + FINAL_FRAC)


def byte_mass(backend: Backend, shown: str) -> np.ndarray:
    """P(B) + P(I) for every byte of the shown text: the mean over the tokens covering it,
    0 where none does (19.13)."""
    n = len(shown.encode("utf-8"))
    total, count = np.zeros(n, np.float64), np.zeros(n, np.int64)
    if n:
        ids, spans, special = encode_checked(backend, shown)
        probs = backend.probabilities(ids)
        if len(probs) != len(ids):
            raise ValueError("the model returned a different number of tokens")
        for (a, b), sp, p in zip(spans, special, probs, strict=True):
            if not sp:
                if not 0.0 <= p <= 1.0001:      # also refuses NaN, which would compare false
                    raise ValueError("the model returned something that is not a probability")
                total[a:b] += p
                count[a:b] += 1
    return np.divide(total, count, out=np.zeros(n, np.float64), where=count > 0)


def candidates(backend: Backend, shown: str) -> list[dict]:
    """The grammar's phrases of the shown text, scored by this encoder (15.3)."""
    return EV.candidates(shown, byte_mass(backend, shown))


# ---------------------------------------------------------------------------------------
# Files.
# ---------------------------------------------------------------------------------------
def file_sha(path: Path) -> str:
    return FZ.sha256_file(path)


def peak_rss() -> int:
    rss = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    return rss if sys.platform == "darwin" else rss * 1024


def check_carried_code(pins: P.Pins) -> dict:
    """The carried-over files are the pinned ones; returns the digests of this arm's own two."""
    for rel, want in sorted(pins.code_sha256.items()):
        FZ.check_digest(HERE.parent / rel, want, f"carried-over file {rel}")
    return {n: file_sha(HERE / n) for n in ("encoder_arm.py", "encoder_torch.py")}


def write_json(path: Path, doc: dict) -> None:
    """Atomic and private: a reader never sees half a record."""
    tmp = path.with_name(path.name + ".tmp")
    with paths.open_private(tmp, "run record", "wb") as fh:
        fh.write((json.dumps(doc, indent=1, sort_keys=True) + "\n").encode("utf-8"))
        fh.flush()
        os.fsync(fh.fileno())
    os.replace(tmp, path)


def read_json(path: Path, what: str) -> dict:
    return FZ.parse_json(FZ.read_bytes(path, what), what)


def private_dir(path: Path, what: str) -> Path:
    path = Path(path)
    paths.refuse_inside_repo(path, what)
    path.mkdir(mode=0o700, parents=True, exist_ok=True)
    return path


def ckpt_name(seed: int, lr: float, step: int) -> str:
    return f"e-s{seed}-lr{lr:g}-step{step}.safetensors"


def verified_encoder_dir(model_dir: Path, pins: P.Pins) -> None:
    FZ.verify_encoder_files(model_dir, pins.encoder_files)


# ---------------------------------------------------------------------------------------
# train.
# ---------------------------------------------------------------------------------------
def chosen_lr(selection: Path, pins: P.Pins, code: dict) -> float:
    sel = read_json(selection, "seed-0 selection")
    FZ.need(sel.get("seed") == 0 and sel.get("selected", {}).get("lr") in LRS and sorted(sel.get("lrs", [])) == list(LRS)
            and sel.get("settings") == len(LRS) * len(CKPTS) * len(TAUS),
            "--selection must be the seed-0 selection over the three learning rates")
    FZ.need(sel.get("reports_sha256") == pins.reports_sha256 and sel.get("code_sha256") == code,
            "--selection was made from other data or other code")
    return sel["selected"]["lr"]


def cmd_train(a, *, pins: P.Pins = P.PRODUCTION, make=torch_backend, clock=time.monotonic) -> int:
    FZ.need(a.seed in SEEDS, f"--seed must be one of {SEEDS}")
    if a.seed == 0:
        FZ.need(a.lr in LRS and a.selection is None, f"seed 0 takes --lr, one of {LRS}, and no --selection")
        lr = a.lr
    else:
        FZ.need(a.lr is None and a.selection is not None, "seeds 1 and 2 take their rate from --selection, not --lr")
    code = check_carried_code(pins)
    if a.seed != 0:
        lr = chosen_lr(a.selection, pins, code)
    verified_encoder_dir(a.model_dir, pins)
    run = private_dir(a.run, "--run")
    start, t0, c0 = clock(), time.time(), time.process_time()

    train = FZ.read_split(a.reports, pins.reports_sha256, ("train",))
    backend = make(a.model_dir, a.seed)
    pools = build_examples(train, backend)
    FZ.need(all(pools[k] for k in ("pos", "neg")), "the train split has an empty pos or neg pool")

    identity = dict(seed=a.seed, lr=lr, steps=STEPS, reports_sha256=pins.reports_sha256, code_sha256=code)
    state_file = run / "run.json"
    if state_file.exists():
        rec = read_json(state_file, "run record")
        FZ.need({k: rec.get(k) for k in identity} == identity,
                "this run directory belongs to another run, or the code or data changed: use a new directory")
        FZ.need(rec["environment"] == backend.environment(),
                "the machine or library versions changed since the run began: rerun unchanged in a new directory")
        if rec["done"]:
            print("run already complete")
            return 0
        if rec["step"]:
            state = run / f"state-{rec['step']}.safetensors"
            FZ.need(file_sha(state) == rec["state_sha256"], "the saved training state does not match its record")
            backend.load_state(state)
    else:
        FZ.need(not any(run.iterdir()), "--run is not empty and holds no run record")
        rec = dict(identity, step=0, done=False, checkpoints={}, losses={}, state_sha256=None, resumes=0, wall_s=0.0,
                   cpu_s=0.0, peak_rss_bytes=0, environment=backend.environment(), param_count=backend.param_count(),
                   pool_sizes={k: len(v) for k, v in pools.items()}, batches_sha256=None)
    rec["resumes"] += rec["step"] > 0
    used = (rec["wall_s"], rec["cpu_s"])

    # Redraw every batch already used: the generator then stands where it stood, and the
    # running digest of the batches is the one a single unbroken run would have.
    rng, manifest = np.random.default_rng(a.seed), hashlib.sha256()

    def next_batch():
        batch = draw_batch(rng, pools)
        manifest.update(json.dumps([[x.ids, x.labels] for x in batch]).encode())
        return batch

    for _ in range(rec["step"]):
        next_batch()
    FZ.need(rec["batches_sha256"] in (None, manifest.hexdigest()), "the redrawn batches differ from those trained on")

    def record(state: Path | None) -> None:
        """Write the run record, then drop every other state file (and any half-written one):
        each is about 1.8 GB, and a finished run keeps none."""
        rec.update(state_sha256=None if state is None else file_sha(state), batches_sha256=manifest.hexdigest(),
                   wall_s=used[0] + time.time() - t0, cpu_s=used[1] + time.process_time() - c0,
                   peak_rss_bytes=max(rec["peak_rss_bytes"], peak_rss()))
        write_json(state_file, rec)
        for old in run.glob("state-*.safetensors*"):
            if old != state:
                old.unlink()

    def checkpoint_state() -> None:
        state = run / f"state-{rec['step']}.safetensors"
        backend.save_state(state)
        record(state)

    write_json(state_file, rec)
    while rec["step"] < STEPS:
        batch = next_batch()
        loss = backend.train_step([x.ids for x in batch], [x.labels for x in batch], lr_at(rec["step"], lr))
        FZ.need(math.isfinite(loss), f"loss is not finite at step {rec['step'] + 1}")
        rec["step"] += 1
        n = rec["step"]
        if n % 50 == 0:
            rec["losses"][str(n)] = round(loss, 6)
            print(f"[seed {a.seed} lr {lr:g}] step {n} loss {loss:.4f} ({clock() - start:.0f}s)", flush=True)
        if n in CKPTS:
            path = run / ckpt_name(a.seed, lr, n)
            backend.save_weights(path)
            rec["checkpoints"][str(n)] = dict(file=path.name, file_sha256=file_sha(path),
                                              batches_sha256=manifest.hexdigest())
        out_of_time = a.max_minutes is not None and clock() - start >= 60 * a.max_minutes
        if n < STEPS and (n % SAVE_EVERY == 0 or n in CKPTS or out_of_time):
            checkpoint_state()
            if out_of_time:
                print(f"paused at step {n}; run the same command again")
                return PAUSED
    rec["done"] = True
    record(None)
    print(json.dumps(dict(seed=a.seed, lr=lr, checkpoints=rec["checkpoints"]), indent=1))
    return 0


def finished_run(run: Path, pins: P.Pins, code: dict) -> dict:
    """A run record that is complete and was made by this code from the pinned data."""
    rec = read_json(Path(run) / "run.json", "run record")
    FZ.need(rec.get("done") is True and rec.get("step") == STEPS, f"run {run} is not complete")
    FZ.need(rec.get("reports_sha256") == pins.reports_sha256 and rec.get("code_sha256") == code,
            f"run {run} was made from other data or other code")
    FZ.need(rec.get("seed") in SEEDS and rec.get("lr") in LRS and set(rec.get("checkpoints", {})) == {str(c) for c in CKPTS},
            f"run {run}: not a run of the budget")
    for step, c in rec["checkpoints"].items():
        FZ.need(c["file"] == ckpt_name(rec["seed"], rec["lr"], int(step)), f"run {run}: unexpected checkpoint name")
    return rec


# ---------------------------------------------------------------------------------------
# tag: every checkpoint of a run over the dev P-all rows. Private output.
# ---------------------------------------------------------------------------------------
def dev_rows(reports: Path, pins: P.Pins) -> list[dict]:
    rows = [r for r in FZ.read_split(reports, pins.reports_sha256, ("dev",)) if r["numdays"] is not None]
    return sorted(rows, key=lambda r: S._row_key(r["id"]))


def read_tags(path: Path, header: dict) -> list[dict]:
    """The complete lines of a tag file after its header; a half-written last line is dropped."""
    if not path.exists():
        return []
    lines = path.read_bytes().split(b"\n")[:-1]
    if not lines:
        return []
    FZ.need(FZ.parse_json(lines[0], "tag header") == {TAG_HEADER: header},
            f"{path.name} belongs to another checkpoint or code: remove it and tag again")
    return [FZ.parse_json(x, "tag line") for x in lines[1:]]


def cmd_tag(a, *, pins: P.Pins = P.PRODUCTION, make=torch_backend, clock=time.monotonic) -> int:
    code = check_carried_code(pins)
    verified_encoder_dir(a.model_dir, pins)
    paths.refuse_inside_repo(Path(a.run), "--run")
    rec = finished_run(a.run, pins, code)
    rows = dev_rows(a.reports, pins)
    ids = [r["id"] for r in rows]
    backend = make(a.model_dir, rec["seed"])
    FZ.need(backend.environment() == rec["environment"],
            "the machine or library versions differ from the ones this run trained on: its tags would mix two")
    start = clock()
    for step in CKPTS:
        ck = rec["checkpoints"][str(step)]
        path = Path(a.run) / ck["file"]
        FZ.need(file_sha(path) == ck["file_sha256"], f"checkpoint {ck['file']}: digest differs from the run record")
        out = Path(a.run) / f"dev-tags-step{step}.jsonl"
        header = dict(file_sha256=ck["file_sha256"], code_sha256=code, rows=len(rows))
        done = read_tags(out, header)
        FZ.need([x["id"] for x in done] == ids[: len(done)], f"{out.name}: rows are not the dev rows in order")
        if len(done) == len(rows):
            continue
        backend.load_weights(path)
        # Rewrite what is complete, so that a half line left by a crash is not appended to.
        with paths.open_private(out, "dev tags", "wb") as fh:
            fh.write((EV.canon({TAG_HEADER: header}) + "\n").encode("utf-8"))
            fh.write("".join(EV.canon(x) + "\n" for x in done).encode("utf-8"))
            for r in rows[len(done):]:
                if a.max_minutes is not None and clock() - start >= 60 * a.max_minutes:
                    print(f"paused in {out.name}; run the same command again")
                    return PAUSED
                shown, cut = S.truncate(r["text"])
                c0 = time.process_time()
                cands = candidates(backend, shown)
                line = dict(id=r["id"], cands=cands, truncated=cut, cpu_s=round(time.process_time() - c0, 6))
                fh.write((EV.canon(line) + "\n").encode("utf-8"))
                fh.flush()
        print(f"tagged {out.name}", flush=True)
    return 0


# ---------------------------------------------------------------------------------------
# select: the 16.3 rule on dev, with 19.13's ties. No model.
# ---------------------------------------------------------------------------------------
def select_encoder(grid: dict) -> tuple[tuple, str]:
    """(lr, checkpoint, tau) -> (chosen key, tier). The tiers of ``evaluate.select_plus``::

        1. abstention <= 2% AND wrong <= 2% on phrase-answerable rows: lowest P-all wrong rate
        2. else abstention <= 2%: lowest phrase-answerable wrong rate
        3. else lowest phrase-answerable abstention

    Ties: the lower P-all wrong rate, the lower learning rate, the earlier checkpoint, the
    lower tau (19.13). ``select_plus`` cannot be called: its ties order v1 and v2."""
    def rate(v):
        return 1.0 if v is None else v

    def wr(k):
        return rate(grid[k]["p_all"]["wrong_rate"])

    def pw(k):
        return rate(grid[k]["bar"]["phrase"]["wrong_rate"])

    def abst(k):
        return rate(grid[k]["bar"]["phrase"]["abstain_rate"])

    ok = [k for k in grid if abst(k) <= S.BAR_ABSTAIN]
    both = [k for k in ok if pw(k) <= S.BAR_WRONG]
    if both:
        return min(both, key=lambda k: (wr(k), k)), "both"
    if ok:
        return min(ok, key=lambda k: (pw(k), wr(k), k)), "abstention"
    return min(grid, key=lambda k: (abst(k), wr(k), k)), "none"


def cmd_select(a, *, pins: P.Pins = P.PRODUCTION) -> int:
    code = check_carried_code(pins)
    FZ.need(a.seed in SEEDS, f"--seed must be one of {SEEDS}")
    recs = [finished_run(r, pins, code) for r in a.runs]
    FZ.need(all(r["seed"] == a.seed for r in recs), "every run must have the seed being selected")
    lrs = sorted(r["lr"] for r in recs)
    if a.seed == 0:
        FZ.need(lrs == list(LRS), "seed 0 selects over exactly one run at each of the three learning rates")
    else:
        FZ.need(len(recs) == 1, "seeds 1 and 2 select within their one run")
    rows = dev_rows(a.reports, pins)
    shown = {r["id"]: S.truncate(r["text"])[0] for r in rows}
    views = {k: v.encode("utf-8") for k, v in shown.items()}
    kinds = {r["id"]: S.answerable(r, len(views[r["id"]])) for r in rows}
    dread = {r["id"]: D.read(shown[r["id"]]) for r in rows}

    grid, ckpts, infer = {}, {}, {}
    for run, rec in zip(a.runs, recs, strict=True):
        for step in CKPTS:
            ck = rec["checkpoints"][str(step)]
            header = dict(file_sha256=ck["file_sha256"], code_sha256=code, rows=len(rows))
            tags = read_tags(Path(run) / f"dev-tags-step{step}.jsonl", header)
            FZ.need([x["id"] for x in tags] == [r["id"] for r in rows],
                    f"run {run}: step {step} is not tagged for every dev row")
            cands = {x["id"]: x["cands"] for x in tags}
            key_ck = (rec["lr"], step)
            ckpts[key_ck] = ck
            infer[key_ck] = round(sum(x["cpu_s"] for x in tags) / max(1, len(tags)), 4)
            for tau in TAUS:
                outs, pairs = [], []
                for r in rows:
                    d, _ = EV.combine(EV.decide_cand(views[r["id"]], cands[r["id"]], tau), dread[r["id"]])
                    o = G.score(tuple(d["answer"]) if d["answer"] else None, r["numdays"])
                    outs.append(o)
                    pairs.append((kinds[r["id"]], o))
                grid[(rec["lr"], step, tau)] = dict(p_all=S.tally(outs), bar=S.bar(pairs))
    key, tier = select_encoder(grid)
    lr, step, tau = key
    doc = dict(seed=a.seed, lrs=lrs, settings=len(grid), dev_p_all=len(rows), reports_sha256=pins.reports_sha256,
               code_sha256=code, grid={f"{r:g}:{c}@{t}": m for (r, c, t), m in sorted(grid.items())},
               selected=dict(lr=lr, checkpoint=step, tau=tau, phrase_bar_met_on_dev=tier, file=ckpts[(lr, step)]["file"],
                             file_sha256=ckpts[(lr, step)]["file_sha256"],
                             inference_cpu_s_per_report=infer[(lr, step)]))
    write_new(a.out, doc)
    print(json.dumps(doc["selected"], indent=1))
    return 0


def write_new(path: Path, doc: dict) -> None:
    """A committed, counts-only record. Never overwrites."""
    try:
        with open(path, "x", encoding="utf-8") as fh:
            fh.write(json.dumps(doc, indent=1, sort_keys=True) + "\n")
    except OSError as e:
        raise FZ.Refused(f"cannot create {path} ({e.strerror})") from None


# ---------------------------------------------------------------------------------------
# collect: the one record that goes on the results branch, and the freeze's E entry.
# ---------------------------------------------------------------------------------------
RUN_FIELDS = ("seed", "lr", "steps", "resumes", "wall_s", "cpu_s", "peak_rss_bytes", "param_count", "pool_sizes",
              "losses", "checkpoints", "batches_sha256", "environment", "code_sha256", "reports_sha256")


def cmd_collect(a, *, pins: P.Pins = P.PRODUCTION) -> int:
    """Only the named fields are copied, so nothing per report can travel with them."""
    code = check_carried_code(pins)
    recs = [finished_run(r, pins, code) for r in a.runs]
    sels = {s["seed"]: s for s in (read_json(p, "selection") for p in a.selections)}
    FZ.need(len(a.selections) == 3 and set(sels) == set(SEEDS), "need the selections of seeds 0, 1 and 2")
    lr = sels[0]["selected"]["lr"]
    want = sorted([(0, x) for x in LRS] + [(1, lr), (2, lr)])
    FZ.need(sorted((r["seed"], r["lr"]) for r in recs) == want, f"need exactly the five runs {want}")
    seeds = {}
    for seed, sel in sels.items():
        got = sel["selected"]
        rec = next(r for r in recs if r["seed"] == seed and r["lr"] == got["lr"])
        FZ.need(sel["code_sha256"] == code and sel["reports_sha256"] == pins.reports_sha256
                and rec["checkpoints"][str(got["checkpoint"])]["file_sha256"] == got["file_sha256"],
                f"the selection of seed {seed} does not match its run")
        seeds[str(seed)] = {k: got[k] for k in ("file", "file_sha256", "lr", "checkpoint", "tau")}
    write_new(a.out, dict(runs=[{k: r[k] for k in RUN_FIELDS} for r in recs],
                          selections={str(k): v for k, v in sorted(sels.items())},
                          freeze_arm_E=dict(status="pinned", seeds=seeds),
                          collected_on=dict(python=platform.python_version(), platform=platform.platform(),
                                            cpus=os.cpu_count())))
    return 0


# ---------------------------------------------------------------------------------------
# probe: speed, memory and bit-exact resumption, on random token ids (no VAERS text).
# ---------------------------------------------------------------------------------------
def cmd_probe(a, *, pins: P.Pins = P.PRODUCTION, make=torch_backend) -> int:
    verified_encoder_dir(a.model_dir, pins)
    work = private_dir(a.work, "--work")
    rng = np.random.default_rng(0)
    batches = [([[int(x) for x in rng.integers(100, 40000, a.length)] for _ in range(16)],
                [[int(x) for x in rng.integers(0, 3, a.length)] for _ in range(16)]) for _ in range(4)]

    def digest(backend):
        path = work / "probe.safetensors"
        backend.save_weights(path)
        out = file_sha(path)
        path.unlink()
        return out

    backend = make(a.model_dir, 0)
    t0 = time.time()
    for i, (x, y) in enumerate(batches):
        backend.train_step(x, y, 2e-5)
        if i == 1:
            backend.save_state(work / "probe-state.safetensors")
    per_step = (time.time() - t0) / len(batches)        # includes one state save
    first = digest(backend)
    del backend
    backend = make(a.model_dir, 0)
    backend.load_state(work / "probe-state.safetensors")
    for x, y in batches[2:]:
        backend.train_step(x, y, 2e-5)
    same = digest(backend) == first
    (work / "probe-state.safetensors").unlink()
    print(json.dumps(dict(seconds_per_step=round(per_step, 2), five_runs_hours=round(per_step * STEPS * 5 / 3600, 1),
                          resume_is_bit_exact=same, peak_rss_bytes=peak_rss(), environment=backend.environment()), indent=1))
    FZ.need(same, "a resumed run did not reproduce an unbroken one: do not start the runs")
    return 0


def parser() -> argparse.ArgumentParser:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0], allow_abbrev=False)
    sub = ap.add_subparsers(dest="cmd", required=True)

    def add(name, *flags):
        p = sub.add_parser(name, allow_abbrev=False)
        for f, kw in flags:
            p.add_argument(f, **kw)
        return p

    path = dict(type=Path, required=True)
    minutes = ("--max-minutes", dict(type=float, help="save and exit 75 after this long"))
    add("probe", ("--model-dir", path), ("--work", path), ("--length", dict(type=int, default=512)))
    add("train", ("--reports", path), ("--model-dir", path), ("--run", path), ("--seed", dict(type=int, required=True)),
        ("--lr", dict(type=float)), ("--selection", dict(type=Path)), minutes)
    add("tag", ("--reports", path), ("--model-dir", path), ("--run", path), minutes)
    add("select", ("--reports", path), ("--seed", dict(type=int, required=True)),
        ("--runs", dict(type=Path, nargs="+", required=True)), ("--out", path))
    add("collect", ("--runs", dict(type=Path, nargs="+", required=True)),
        ("--selections", dict(type=Path, nargs="+", required=True)), ("--out", path))
    return ap


def main(argv: list[str] | None = None) -> int:
    a = parser().parse_args(argv)
    try:
        return {"probe": cmd_probe, "train": cmd_train, "tag": cmd_tag, "select": cmd_select, "collect": cmd_collect}[a.cmd](a)
    except FZ.Refused as e:
        raise SystemExit(f"encoder arm refused: {e}") from None


if __name__ == "__main__":
    raise SystemExit(main())
