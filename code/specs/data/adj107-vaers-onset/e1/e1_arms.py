"""e1_arms.py -- what actually reads the test narratives.

A *runner* is one arm at one setting. The evaluator gives it ``(row id, shown narrative)``
pairs and nothing else -- no label, no NUMDAYS, no split -- so no arm can see an answer::

    preflight()  -> loads and digest-checks weights, imports libraries, reads one made-up
                    sentence. Runs for EVERY arm before the test split is claimed, so that a
                    missing library cannot use up the single read.
    release()    -> drops anything large. Called after preflight and after the arm's turn, so two
                    multi-gigabyte GGUFs are never resident together (an out-of-memory kill after
                    the claim would use up the read)
    load()       -> brings it back for the arm's turn
    run(rows)    -> {row id: {"answer": [lo, hi] | None, "why": str, "cites": [...], ...}}

Runners exist for A+ (frozen, retrained and per-seed), E (per seed), A0 and B1/B2. M needs
no narrative. **F (the frontier model) has no runner yet**: a freeze that pins it is refused
here, before anything is read.
"""

from __future__ import annotations

import gc
import time
from pathlib import Path

import e1_freeze as FZ
import e1_pins as P
import encoder_arm as EA
import evaluate as EV
import llm_arm as LA
import onset as G
import paths
import score as S

SYNTHETIC = "Patient developed a rash 2 days after the vaccine was given."
#: made up: a full-length input with multibyte characters and U+2028, for the encoder's preflight
SYNTHETIC_LONG = S.truncate((SYNTHETIC + " Temp 38\u00b0C, na\u00efve caf\u00e9 \U0001f912\u2028") * 60)[0]


class APlus:
    """A+ (16.3): the grammar's candidates scored by the byte tagger, D v2 as fallback, a clash
    abstains. The weights are loaded once, after both of their digests matched."""

    def __init__(self, entry: dict, weights_dir: Path):
        self.entry, self.path = entry, Path(weights_dir) / entry["file"]
        self.params = None
        self.param_count = None
        self._dates: dict[str, dict] = {}          # D's reading per narrative, for the tau sweep

    def load(self) -> None:
        pass                                       # under a megabyte: stays loaded

    def release(self) -> None:
        pass

    def preflight(self) -> None:
        import adj107_core as C  # JAX is imported only when an arm needs it
        import dates as D

        FZ.need(not self.path.is_symlink(), f"checkpoint {self.path.name} is a symlink")
        FZ.check_digest(self.path, self.entry["file_sha256"], f"checkpoint {self.path.name}")
        self.C, self.D = C, D
        try:
            self.params = C.load_weights(str(self.path))
        except (OSError, KeyError, ValueError) as e:
            raise FZ.Refused(f"checkpoint {self.path.name} does not load ({type(e).__name__})") from None
        FZ.need(C.weights_sha256(self.params) == self.entry["weights_sha256"],
                f"checkpoint {self.path.name}: parameter digest differs from the freeze")
        self.param_count = C.param_count(self.params)
        self.run([("0#1", SYNTHETIC)])

    def candidates(self, shown: str) -> list[dict]:
        return EV.candidates(shown, EV.byte_mass(self.C, self.params, shown.encode("utf-8")))

    def decide(self, shown: str, cands: list[dict], tau: float, fresh: bool = False) -> dict:
        """Deterministic: recorded candidates -> decision. ``fresh`` re-reads the dates instead of
        using the cache, which is how replay is checked."""
        if fresh or shown not in self._dates:
            self._dates[shown] = self.D.read(shown)
        d, _ = EV.combine(EV.decide_cand(shown.encode("utf-8"), cands, tau), self._dates[shown])
        return d

    def run(self, rows: list[tuple[str, str]]) -> dict[str, dict]:
        out = {}
        for rid, shown in rows:
            c = self.candidates(shown)
            out[rid] = dict(self.decide(shown, c, self.entry["tau"]), cands=c)
        return out

    def replay(self, rows: list[tuple[str, str]], first: dict) -> bool:
        tau = self.entry["tau"]
        return all(EV.canon(dict(self.decide(shown, first[rid]["cands"], tau, fresh=True), cands=first[rid]["cands"]))
                   == EV.canon(first[rid]) for rid, shown in rows)


class Encoder(APlus):
    """E (19.13), one seed: A+ with the pretrained encoder scoring the candidates in place of
    the byte tagger. The decision, the date fallback, the clash rule and the replay are A+'s.

    ``make`` builds the model behind ``encoder_arm.Backend``; the real one needs torch."""

    def __init__(self, entry: dict, weights_dir: Path, seed: int, encoder_dir: Path, files: dict, make):
        super().__init__(entry, weights_dir)
        self.seed, self.encoder_dir, self.files, self.make = seed, Path(encoder_dir), files, make
        self.backend = None

    def load(self) -> None:
        if self.backend is not None:
            return
        FZ.verify_encoder_files(self.encoder_dir, self.files)
        FZ.need(not self.path.is_symlink(), f"checkpoint {self.path.name} is a symlink")
        FZ.check_digest(self.path, self.entry["file_sha256"], f"checkpoint {self.path.name}")
        backend = self.make(self.encoder_dir, self.seed)
        backend.load_weights(self.path)
        self.backend = backend

    def release(self) -> None:
        self.backend = None
        gc.collect()

    def preflight(self) -> None:
        import dates as D

        self.D = D
        try:
            self.load()
            self.param_count = self.backend.param_count()
            self.run([("0#1", SYNTHETIC), ("0#2", SYNTHETIC_LONG)])
        except (ImportError, OSError, RuntimeError, ValueError, KeyError, AttributeError, MemoryError) as e:
            raise FZ.Refused(f"arm E cannot run ({type(e).__name__}: {e})") from None

    def candidates(self, shown: str) -> list[dict]:
        return EA.candidates(self.backend, shown)


class A0:
    """The rule baseline (6.1): the grammar and context filter alone."""

    param_count = 0

    def load(self) -> None:
        pass

    def release(self) -> None:
        pass

    def preflight(self) -> None:
        self.run([("0#1", SYNTHETIC)])

    def run(self, rows):
        out = {}
        for rid, shown in rows:
            x = G.a0_answer(shown)
            if x is None:
                out[rid] = dict(answer=None, why="abstain", cites=[])
            else:
                raw = shown.encode("utf-8")
                out[rid] = dict(answer=[x[0], x[1]], why="answered",
                                cites=[dict(byte_start=x[2], byte_end=x[3], quote=raw[x[2]:x[3]].decode("utf-8", "replace"))])
        return out

    def replay(self, rows, first) -> bool:
        return EV.canon(self.run(rows)) == EV.canon({rid: first[rid] for rid, _ in rows})


#: what ``LocalModel.run`` returns besides ``raw``, saved so confidences can be recomputed (18.2)
LLM_RECORD = ("steps", "steps_ok", "finish_reason", "prompt_tokens", "gen_tokens", "prompt_s", "wall_s")


def llm_row(raw: str, shown: str, steps: list | None) -> dict:
    """One completion -> decision, never raising. The grammar allows ``\\uXXXX`` escapes, so a
    model can emit a lone surrogate, which ``score.llm_answer`` cannot encode. Such a completion
    is unparseable (an abstention), not a crash that would use up the read."""
    try:
        o, _ = S.parse_llm(raw)
        if o is not None:
            o["quote"].encode("utf-8")
        a = S.llm_answer(raw, shown)
        cites = []
        if a["answer"] is not None:
            q = o["quote"].encode("utf-8")
            at = shown.encode("utf-8").find(q)
            cites = [dict(byte_start=at, byte_end=at + len(q) if at >= 0 else -1, quote=o["quote"])]
        conf = S.llm_confidence(raw, steps) if steps else None
    except (UnicodeError, ValueError, OverflowError) as e:
        return dict(answer=None, why=f"unparseable:{type(e).__name__}", cited=False, widened=False, cites=[],
                    raw=raw.encode("utf-8", "replace").decode("utf-8"), confidence=None)
    return dict(a, cites=cites, raw=raw, confidence=conf)


class LLM:
    """B1 / B2: the frozen prompt bundle on a pinned GGUF (12.4). ``LocalModel.load`` checks
    the file's sha256. Raw completions are kept; score.py turns them into answers."""

    def __init__(self, key: str, models_dir: Path):
        self.spec = LA.MODELS[key]
        self.models_dir = str(models_dir)
        self.model = None
        self.param_count = None

    def load(self) -> None:
        if self.model is None:
            self.model = LA.LocalModel(self.spec, self.models_dir).load()
            self.prompts = LA.load_prompts()

    def release(self) -> None:
        self.model = None
        gc.collect()

    def _complete(self, shown: str) -> dict:
        toks = LA.tokenize(self.model.llm, LA.segments(self.prompts, self.spec.chat, shown), self.model.bos)
        return self.model.run(toks, record=True)

    def preflight(self) -> None:
        try:
            self.load()
            res = self._complete(SYNTHETIC)
            # without a working recorder the risk-coverage curve (18.2) would silently be empty
            FZ.need(res.get("steps_ok") is True, f"LLM arm {self.spec.tag}: the log-probability recorder does not work")
            self.param_count = int(self.model.llm._model.n_params())      # 19.6: parameters
        except (ImportError, OSError, RuntimeError, ValueError, AttributeError) as e:
            raise FZ.Refused(f"LLM arm {self.spec.tag} cannot run ({type(e).__name__}: {e})") from None

    def run(self, rows):
        out = {}
        for rid, shown in rows:
            res = self._complete(shown)
            row = llm_row(res["raw"], shown, res.get("steps") if res.get("steps_ok") else None)
            out[rid] = dict(row, **{k: res.get(k) for k in LLM_RECORD})
        return out


def build_runners(arms: dict, weights_dir: Path, models_dir: Path, *, encoder_dir: Path | None = None,
                  encoder_files: dict = P.ENCODER_FILES, make_encoder=EA.torch_backend) -> dict:
    """name -> runner for every pinned arm but M; A+2018 and E become one runner per seed."""
    runners = {}
    for name, e in arms.items():
        if e["status"] != "pinned" or name == "M":
            continue
        if name in ("A+frozen", "A+2019-retrained"):
            runners[name] = APlus({k: v for k, v in e.items() if k != "status"}, weights_dir)
        elif name == "A+2018":
            for s in FZ.SEEDS:
                runners[f"A+2018/s{s}"] = APlus(e["seeds"][s], weights_dir)
        elif name == "E":
            FZ.need(encoder_dir is not None, "arm E needs the encoder directory")
            for s in FZ.SEEDS:
                runners[f"E/s{s}"] = Encoder(e["seeds"][s], weights_dir, int(s), encoder_dir, encoder_files, make_encoder)
        elif name == "A0":
            runners[name] = A0()
        elif name in FZ.LLM_ARMS:
            runners[name] = LLM(FZ.LLM_ARMS[name], models_dir)
        else:
            raise FZ.Refused(f"arm {name} is pinned but this evaluator has no runner for it yet; "
                             "add one (and re-freeze) before the test split can be read")
    return runners


def timed(runner, rows, sink: Path, chunk: int, truncated: set[str]) -> tuple[dict, dict]:
    """(decisions, cost). The RSS figure is the whole process's high-water mark so far, preflight
    included: it is NOT one arm's peak (README 19.16)."""
    import resource
    import sys

    t0, c0 = time.time(), time.process_time()
    out = {}
    with paths.open_private(sink, "run output", "wb") as fh:
        for k in range(0, len(rows), chunk):
            part = runner.run(rows[k:k + chunk])
            fh.write("".join(EV.canon(dict(d, id=i, truncated=i in truncated)) + "\n"
                             for i, d in part.items()).encode("utf-8"))
            fh.flush()
            out.update(part)
    wall, cpu = time.time() - t0, time.process_time() - c0
    rss = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    if sys.platform != "darwin":
        rss *= 1024                                  # Linux reports KiB, macOS bytes
    n = max(1, len(rows))
    return out, dict(rows=len(rows), cpu_s_per_report=round(cpu / n, 4), wall_s_per_report=round(wall / n, 4),
                     process_peak_rss_bytes=rss, parameters=runner.param_count)
