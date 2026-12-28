"""One resident expert, chosen only from a closed immutable artifact registry.

The cache owns no host authority. Reading, decoding, releasing and inference are
separate injected operations. An adapter can use memory, local grants or object
streams without changing this ordering and integrity contract.
"""

import re
from dataclasses import dataclass

from medical_artifact_transport import Artifact, fetch


@dataclass(frozen=True)
class Expert:
    name: str
    artifact: Artifact

    def __post_init__(self):
        if (
            type(self.name) is not str
            or not re.fullmatch(r"[a-z][a-z0-9_]{0,63}", self.name)
            or type(self.artifact) is not Artifact
        ):
            raise ValueError("explicit expert identity and closed artifact required")


@dataclass(frozen=True)
class Result:
    expert: Expert
    raw: object


@dataclass(frozen=True)
class Statistics:
    successful_loads: int
    cache_hits: int
    evictions: int
    verified_bytes: int
    resident: str | None


class Pager:
    """Sequential one-model cache with explicit backend release semantics.

    Evict *before* fetching a replacement: otherwise a supposedly one-expert cache
    briefly keeps two decoded models. Temporary verified byte buffers still cost
    memory and must be included in the external whole-process resource campaign.
    A failed release closes the cache, since the backend's memory state is unknown.
    """

    def __init__(self, experts, *, reader, load, release, infer):
        if (
            type(experts) is not tuple
            or not 1 <= len(experts) <= 16
            or any(type(expert) is not Expert for expert in experts)
            or len({expert.name for expert in experts}) != len(experts)
            or not callable(getattr(reader, "open", None))
            or not all(callable(operation) for operation in (load, release, infer))
        ):
            raise ValueError("closed registry and explicit operations required")
        self._experts = experts
        self._reader, self._load = reader, load
        self._release, self._infer = release, infer
        self._resident = None
        self._model = None
        self._closed = False
        self._loads = self._hits = self._evictions = self._bytes = 0

    @property
    def experts(self):
        return self._experts

    @property
    def statistics(self):
        return Statistics(
            self._loads,
            self._hits,
            self._evictions,
            self._bytes,
            None if self._resident is None else self._resident.name,
        )

    def _drop(self, *, eviction):
        if self._resident is not None:
            model = self._model
            self._model = self._resident = None
            try:
                self._release(model)
            except BaseException:
                self._closed = True
                raise
            if eviction:
                self._evictions += 1

    def _page(self, expert):
        if self._resident == expert:
            self._hits += 1
            return self._model
        self._drop(eviction=True)
        parts = tuple((part.name, fetch(part, self._reader)) for part in expert.artifact.parts)
        self._bytes += sum(len(raw) for _, raw in parts)
        model = self._load(expert, parts)
        if model is None:
            raise ValueError("loader must return an explicit model")
        self._model, self._resident = model, expert
        self._loads += 1
        return model

    def dispatch(self, *, registry, chosen, source):
        """Return untouched per-expert raw output, preserving supplied source bytes.

        The whole chosen tuple is validated before the first read/inference. A
        partial inference failure does not produce a success result or silently
        switch models; the caller retains its independently recorded failure.
        """
        if (
            self._closed
            or type(registry) is not tuple
            or registry != self._experts
            or type(chosen) is not tuple
            or len(chosen) > len(self._experts)
            or any(type(name) is not str for name in chosen)
            or len(set(chosen)) != len(chosen)
            or any(name not in {expert.name for expert in self._experts} for name in chosen)
            or type(source) is not bytes
            or not 1 <= len(source) <= 128
        ):
            raise ValueError("invalid closed source routing request")
        source.decode("utf-8", errors="strict")
        by_name = {expert.name: expert for expert in self._experts}
        return tuple(
            Result(by_name[name], self._infer(self._page(by_name[name]), source)) for name in chosen
        )

    def close(self):
        self._closed = True
        self._drop(eviction=False)

    def __enter__(self):
        if self._closed:
            raise ValueError("cache already closed")
        return self

    def __exit__(self, *_):
        self.close()
