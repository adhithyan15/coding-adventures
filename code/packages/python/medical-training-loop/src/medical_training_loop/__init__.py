"""A complete training control loop with explicit numerical and journal services.

The controller owns *when* updates, durable checkpoints and DEV selection occur.
The supplied backend owns mathematical correctness; the supplied journal owns
atomic persistence and single-writer exclusion. Neither service is discovered
or acquired here. There is deliberately no TEST, champion or publication API.
"""

import json
import math
import re
from dataclasses import asdict, dataclass, field
from hashlib import sha256
from struct import pack
from typing import Protocol

_HASH = re.compile("[0-9a-f]{64}")
_NAME = re.compile("[a-z][a-z0-9_]{0,63}")


def _integer(value, low, high):
    return type(value) is int and low <= value <= high


def _real(value):
    if type(value) is int:
        return abs(value) <= 10**308
    return type(value) is float and math.isfinite(value)


@dataclass(frozen=True)
class Plan:
    """A finite sequence of real draws; -1 denotes trailing masked slots only."""

    batches: tuple[tuple[int, ...], ...]
    unique_rows: int
    coverage_step: int = field(init=False)
    order_hash: str = field(init=False)

    def __post_init__(self):
        if (
            type(self.batches) is not tuple
            or not 1 <= len(self.batches) <= 100000
            or not _integer(self.unique_rows, 1, 2000000)
        ):
            raise ValueError("invalid bounded training plan")
        seen, coverage, draws = set(), 0, 0
        digest = sha256()
        for step, batch in enumerate(self.batches, 1):
            if type(batch) is not tuple or not 1 <= len(batch) <= 128:
                raise ValueError("invalid batch")
            masked, real = False, 0
            digest.update(pack("<I", len(batch)))
            for index in batch:
                if not _integer(index, -1, self.unique_rows - 1):
                    raise ValueError("invalid row index")
                if index == -1:
                    masked = True
                else:
                    if masked:
                        raise ValueError("only trailing padding is allowed")
                    real += 1
                    seen.add(index)
                digest.update(pack("<i", index))
            draws += real
            if not real or draws > 2000000:
                raise ValueError("empty batch or exceeded draw budget")
            if not coverage and len(seen) == self.unique_rows:
                coverage = step
        if not coverage:
            raise ValueError("plan drops unique training rows")
        object.__setattr__(self, "coverage_step", coverage)
        object.__setattr__(self, "order_hash", digest.hexdigest())


@dataclass(frozen=True)
class Policy:
    checkpoint_every: int
    thresholds: tuple[float, ...]
    required_gates: tuple[str, ...]

    def __post_init__(self):
        if not _integer(self.checkpoint_every, 1, 100000):
            raise ValueError("invalid checkpoint interval")
        if (
            type(self.thresholds) is not tuple
            or not 1 <= len(self.thresholds) <= 16
            or any(not _real(t) or not 0 <= t <= 1 for t in self.thresholds)
            or len(set(self.thresholds)) != len(self.thresholds)
        ):
            raise ValueError("invalid DEV threshold grid")
        if (
            type(self.required_gates) is not tuple
            or not 1 <= len(self.required_gates) <= 32
            or any(type(n) is not str or not _NAME.fullmatch(n) for n in self.required_gates)
            or len(set(self.required_gates)) != len(self.required_gates)
        ):
            raise ValueError("invalid named DEV gates")


@dataclass(frozen=True)
class State:
    """Opaque bytes include all model, optimizer and numerical RNG state."""

    model: bytes
    optimizer: bytes
    rng: bytes

    def __post_init__(self):
        if any(
            type(v) is not bytes or not 1 <= len(v) <= 64 * 1024 * 1024
            for v in (self.model, self.optimizer, self.rng)
        ):
            raise ValueError("incomplete or oversized numeric state")

    def digest(self):
        # Length prefixes distinguish component boundaries, including arbitrary bytes.
        h = sha256()
        for value in (self.model, self.optimizer, self.rng):
            h.update(pack("<I", len(value)))
            h.update(value)
        return h.hexdigest()


@dataclass(frozen=True)
class Candidate:
    threshold: float
    score: tuple[float, ...]
    gates: tuple[tuple[str, bool], ...]


@dataclass(frozen=True)
class Observation:
    step: int
    candidates: tuple[Candidate, ...]


@dataclass(frozen=True)
class Selection:
    step: int
    threshold: float
    score: tuple[float, ...]


@dataclass(frozen=True)
class Checkpoint:
    binding: str
    step: int
    state: State
    state_hash: str
    observations: tuple[Observation, ...]
    metadata_hash: str = ""

    def digest_metadata(self):
        body = {
            "binding": self.binding,
            "step": self.step,
            "state": self.state_hash,
            "observations": [asdict(o) for o in self.observations],
        }
        return sha256(
            json.dumps(body, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()
        ).hexdigest()


@dataclass(frozen=True)
class Outcome:
    step: int
    draws: int
    best: Selection | None
    status: str


class Backend(Protocol):
    """One explicitly bound numerical session, never shared with another trainer."""

    def start(self) -> None: ...
    def restore(self, state: State, step: int) -> None: ...
    def update(self, indices: tuple[int, ...]) -> float: ...
    def capture(self) -> State: ...
    def development(self, thresholds: tuple[float, ...]) -> tuple[Candidate, ...]: ...


class Journal(Protocol):
    """Already-scoped application journal; no filenames or storage discovery."""

    def latest(self) -> Checkpoint | None: ...
    def commit(self, checkpoint: Checkpoint) -> None: ...


def _binding(plan, identity, policy):
    if (
        type(identity) is not dict
        or len(identity) != 4
        or set(identity) != {"source", "data", "parent", "runtime"}
        or any(type(v) is not str or not _HASH.fullmatch(v) for v in identity.values())
    ):
        raise ValueError("incomplete immutable source/data/model/runtime identity")
    body = {
        "version": 1,
        "identity": identity,
        "order": plan.order_hash,
        "rows": plan.unique_rows,
        "checkpoint_every": policy.checkpoint_every,
        "thresholds": policy.thresholds,
        "gates": policy.required_gates,
    }
    return sha256(json.dumps(body, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


def _candidates(candidates, policy):
    if type(candidates) is not tuple or len(candidates) != len(policy.thresholds):
        raise ValueError("incomplete DEV threshold observations")
    for candidate, threshold in zip(candidates, policy.thresholds, strict=True):
        if (
            type(candidate) is not Candidate
            or not _real(candidate.threshold)
            or candidate.threshold != threshold
            or type(candidate.score) is not tuple
            or not 1 <= len(candidate.score) <= 8
            or any(not _real(s) for s in candidate.score)
            or type(candidate.gates) is not tuple
            or len(candidate.gates) != len(policy.required_gates)
        ):
            raise ValueError("invalid DEV candidate")
        for gate, name in zip(candidate.gates, policy.required_gates, strict=True):
            if (
                type(gate) is not tuple
                or len(gate) != 2
                or type(gate[0]) is not str
                or gate[0] != name
                or type(gate[1]) is not bool
            ):
                raise ValueError("missing, repeated or invalid DEV gate")
    if len({len(c.score) for c in candidates}) != 1:
        raise ValueError("incomparable DEV ranking vectors")


def _winner(observations):
    best = None
    for observation in observations:
        for c in observation.candidates:
            if all(passed for _, passed in c.gates):
                selected = Selection(observation.step, c.threshold, c.score)
                if best is None or (selected.score, -selected.threshold) > (
                    best.score,
                    -best.threshold,
                ):
                    best = selected
    return best


def _validate_history(history, step, plan, policy):
    expected = tuple(
        i
        for i in range(1, step + 1)
        if i >= plan.coverage_step and (i % policy.checkpoint_every == 0 or i == len(plan.batches))
    )
    if type(history) is not tuple or len(history) != len(expected):
        raise ValueError("incomplete DEV checkpoint history")
    dimension = None
    for observation, expected_step in zip(history, expected, strict=True):
        if (
            type(observation) is not Observation
            or type(observation.step) is not int
            or observation.step != expected_step
        ):
            raise ValueError("changed DEV history position")
        _candidates(observation.candidates, policy)
        size = len(observation.candidates[0].score)
        if dimension is not None and size != dimension:
            raise ValueError("changed DEV ranking dimensions")
        dimension = size


def run(
    plan: Plan, identity: dict[str, str], policy: Policy, backend: Backend, journal: Journal
) -> Outcome:
    """Execute the whole bounded update/DEV/checkpoint loop or resume its last commit.

    Journal failures and numerical errors propagate; the caller records failures
    and decides whether restart is authorized. Valid hashes detect changed bytes,
    not malicious attestations from a trusted provider or mislabeled datasets.
    """
    if type(plan) is not Plan or type(policy) is not Policy:
        raise ValueError("plan and policy are required")
    if (len(plan.batches) + policy.checkpoint_every - 1) // policy.checkpoint_every > 1000:
        raise ValueError("checkpoint history exceeds budget")
    binding = _binding(plan, identity, policy)
    checkpoint = journal.latest()
    first, history = 0, ()
    if checkpoint is not None:
        if (
            type(checkpoint) is not Checkpoint
            or checkpoint.binding != binding
            or not _integer(checkpoint.step, 1, len(plan.batches))
            or (checkpoint.step % policy.checkpoint_every and checkpoint.step != len(plan.batches))
            or type(checkpoint.state) is not State
            or checkpoint.state.digest() != checkpoint.state_hash
        ):
            raise ValueError("checkpoint identity, position or payload differs")
        first, history = checkpoint.step, checkpoint.observations
        _validate_history(history, first, plan, policy)
        if checkpoint.digest_metadata() != checkpoint.metadata_hash:
            raise ValueError("checkpoint DEV metadata differs")
        if first < len(plan.batches):
            backend.restore(checkpoint.state, first)
    else:
        backend.start()
    for step in range(first + 1, len(plan.batches) + 1):
        indices = tuple(i for i in plan.batches[step - 1] if i != -1)
        value = backend.update(indices)
        if not _real(value):
            raise ValueError("nonfinite or invalid update loss")
        if step % policy.checkpoint_every == 0 or step == len(plan.batches):
            if step >= plan.coverage_step:
                candidates = backend.development(policy.thresholds)
                _candidates(candidates, policy)
                history += (Observation(step, candidates),)
                _validate_history(history, step, plan, policy)
            state = backend.capture()
            if type(state) is not State:
                raise ValueError("backend did not capture complete numerical state")
            checkpoint = Checkpoint(binding, step, state, state.digest(), history)
            checkpoint = Checkpoint(
                binding, step, state, checkpoint.state_hash, history, checkpoint.digest_metadata()
            )
            journal.commit(checkpoint)
    best = _winner(history)
    return Outcome(
        len(plan.batches),
        sum(i != -1 for batch in plan.batches for i in batch),
        best,
        "selected_development" if best else "rejected_no_eligible_development",
    )
