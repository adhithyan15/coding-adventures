"""Pure complete-checkpoint byte bundles and an explicit application journal bridge.

No directories, files, native descriptors or implicit providers occur here.
The application must implement atomic publish and single-writer exclusion; an
interface and hashes do not prove those storage properties or authenticity.
"""

import json
from collections.abc import Mapping
from dataclasses import asdict
from hashlib import sha256
from types import MappingProxyType

from . import _HASH, _NAME, Candidate, Checkpoint, Observation, State, _integer, _real

_PARTS = {"model.bin", "optimizer.bin", "rng.bin", "metadata.json"}
_META_LIMIT = 8 * 1024 * 1024


def _object(pairs):
    result = {}
    for name, value in pairs:
        if name in result:
            raise ValueError("duplicate JSON key")
        result[name] = value
    return result


def _constant(value):
    raise ValueError("nonfinite JSON constant")


def _loads(raw):
    try:
        return json.loads(raw.decode("utf-8"), object_pairs_hook=_object, parse_constant=_constant)
    except (UnicodeError, RecursionError, json.JSONDecodeError) as error:
        raise ValueError("invalid bounded checkpoint JSON") from error


def _dump(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()


def _keys(value, expected):
    if type(value) is not dict or len(value) != len(expected) or set(value) != expected:
        raise ValueError("checkpoint schema keys differ")


def _metadata(value, state):
    _keys(value, {"binding", "step", "state_hash", "metadata_hash", "observations"})
    if (
        not _integer(value["step"], 1, 100000)
        or any(
            type(value[k]) is not str or not _HASH.fullmatch(value[k])
            for k in ("binding", "state_hash", "metadata_hash")
        )
        or type(value["observations"]) is not list
        or len(value["observations"]) > 1000
    ):
        raise ValueError("invalid checkpoint identity or metadata budget")
    history, previous = [], 0
    for o in value["observations"]:
        _keys(o, {"step", "candidates"})
        if (
            not _integer(o["step"], previous + 1, value["step"])
            or type(o["candidates"]) is not list
            or not 1 <= len(o["candidates"]) <= 16
        ):
            raise ValueError("invalid observation position or candidate budget")
        candidates = []
        for c in o["candidates"]:
            _keys(c, {"threshold", "score", "gates"})
            if (
                not _real(c["threshold"])
                or not 0 <= c["threshold"] <= 1
                or type(c["score"]) is not list
                or not 1 <= len(c["score"]) <= 8
                or any(not _real(s) for s in c["score"])
                or type(c["gates"]) is not list
                or not 1 <= len(c["gates"]) <= 32
            ):
                raise ValueError("invalid candidate score or gate budget")
            for g in c["gates"]:
                if (
                    type(g) is not list
                    or len(g) != 2
                    or type(g[0]) is not str
                    or not _NAME.fullmatch(g[0])
                    or type(g[1]) is not bool
                ):
                    raise ValueError("invalid named gate")
            if len({g[0] for g in c["gates"]}) != len(c["gates"]):
                raise ValueError("duplicate gate")
            candidates.append(
                Candidate(c["threshold"], tuple(c["score"]), tuple(tuple(g) for g in c["gates"]))
            )
        if len({c.threshold for c in candidates}) != len(candidates):
            raise ValueError("duplicate threshold")
        history.append(Observation(o["step"], tuple(candidates)))
        previous = o["step"]
    cp = Checkpoint(
        value["binding"],
        value["step"],
        state,
        value["state_hash"],
        tuple(history),
        value["metadata_hash"],
    )
    if cp.state.digest() != cp.state_hash or cp.digest_metadata() != cp.metadata_hash:
        raise ValueError("checkpoint state or DEV metadata hash differs")
    return cp


def decode_bundle(bundle):
    """Decode one closed, hash-checked bundle; policy/counter checks remain in run/backend."""
    if (
        not isinstance(bundle, Mapping)
        or len(bundle) != 5
        or set(bundle) != _PARTS | {"COMPLETE.json"}
    ):
        raise ValueError("partial or expanded checkpoint bundle")
    for name, raw in bundle.items():
        limit = (
            4096
            if name == "COMPLETE.json"
            else _META_LIMIT
            if name == "metadata.json"
            else 64 * 1024 * 1024
        )
        if type(raw) is not bytes or not 1 <= len(raw) <= limit:
            raise ValueError("checkpoint byte budget exceeded")
    receipt = _loads(bundle["COMPLETE.json"])
    _keys(receipt, {"format", "parts"})
    if receipt["format"] != "medical-training-bundle/1":
        raise ValueError("unknown checkpoint bundle version")
    _keys(receipt["parts"], _PARTS)
    for name in sorted(_PARTS):
        expected = receipt["parts"][name]
        _keys(expected, {"bytes", "sha256"})
        if (
            type(expected["bytes"]) is not int
            or expected["bytes"] != len(bundle[name])
            or type(expected["sha256"]) is not str
            or sha256(bundle[name]).hexdigest() != expected["sha256"]
        ):
            raise ValueError("incomplete or corrupt checkpoint part")
    return _metadata(
        _loads(bundle["metadata.json"]),
        State(bundle["model.bin"], bundle["optimizer.bin"], bundle["rng.bin"]),
    )


def encode_bundle(checkpoint):
    """Return immutable bytes ready for one whole-bundle application transaction."""
    if (
        type(checkpoint) is not Checkpoint
        or type(checkpoint.state) is not State
        or not _integer(checkpoint.step, 1, 100000)
        or any(
            type(getattr(checkpoint, k)) is not str or not _HASH.fullmatch(getattr(checkpoint, k))
            for k in ("binding", "state_hash", "metadata_hash")
        )
        or type(checkpoint.observations) is not tuple
        or len(checkpoint.observations) > 1000
        or any(
            type(o) is not Observation
            or not _integer(o.step, 1, checkpoint.step)
            or type(o.candidates) is not tuple
            or len(o.candidates) > 16
            or any(type(c) is not Candidate for c in o.candidates)
            for o in checkpoint.observations
        )
    ):
        raise ValueError("invalid checkpoint object")
    for o in checkpoint.observations:
        for c in o.candidates:
            if (
                not _real(c.threshold)
                or not 0 <= c.threshold <= 1
                or type(c.score) is not tuple
                or not 1 <= len(c.score) <= 8
                or any(not _real(s) for s in c.score)
                or type(c.gates) is not tuple
                or not 1 <= len(c.gates) <= 32
                or any(
                    type(g) is not tuple
                    or len(g) != 2
                    or type(g[0]) is not str
                    or not _NAME.fullmatch(g[0])
                    or type(g[1]) is not bool
                    for g in c.gates
                )
            ):
                raise ValueError("invalid bounded checkpoint candidate")
    metadata = {
        k: getattr(checkpoint, k) for k in ["binding", "step", "state_hash", "metadata_hash"]
    }
    metadata["observations"] = [asdict(o) for o in checkpoint.observations]
    raw = _dump(metadata)
    if len(raw) > _META_LIMIT:
        raise ValueError("checkpoint metadata byte budget exceeded")
    # Round-trip structural validation happens before bytes reach an application callback.
    _metadata(_loads(raw), checkpoint.state)
    bundle = {
        "model.bin": checkpoint.state.model,
        "optimizer.bin": checkpoint.state.optimizer,
        "rng.bin": checkpoint.state.rng,
        "metadata.json": raw,
    }
    bundle["COMPLETE.json"] = _dump(
        {
            "format": "medical-training-bundle/1",
            "parts": {
                n: {"bytes": len(v), "sha256": sha256(v).hexdigest()} for n, v in bundle.items()
            },
        }
    )
    return MappingProxyType(bundle)


class BlobJournal:
    """Bind a reader of the latest COMPLETE bundle and an atomic whole-bundle publisher.

    The callbacks are trusted, already-scoped application services. This bridge
    supplies no default filesystem backend, partial commit, fallback or retry.
    """

    def __init__(self, read_latest, publish_complete):
        if not callable(read_latest) or not callable(publish_complete):
            raise ValueError("explicit journal bindings are required")
        self._read = read_latest
        self._publish = publish_complete

    def latest(self):
        bundle = self._read()
        return None if bundle is None else decode_bundle(bundle)

    def commit(self, checkpoint):
        self._publish(encode_bundle(checkpoint))
