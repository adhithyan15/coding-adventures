"""Separate positive retention from negative false-positive improvements.

The caller supplies already source-checked per-note joint scores and an explicit
resampling capability. This core cannot load models, inspect TEST, fit thresholds
or promote a checkpoint. Population provenance remains an adapter obligation.
"""

from collections import defaultdict
from collections.abc import Callable, Sequence
from dataclasses import dataclass
from fractions import Fraction
from math import floor

_CASES = ("fresh:original", "fresh:lower", "fresh:upper", "fresh:mixed")


@dataclass(frozen=True)
class Note:
    """Strict-joint correct/gold/predicted frame counts, not independent case votes."""

    identifier: str
    group: str
    stratum: str
    correct: int
    gold: int
    predicted: int

    def __post_init__(self):
        if (
            any(
                type(v) is not str or not 1 <= len(v) <= 256
                for v in (self.identifier, self.group, self.stratum)
            )
            or any(
                type(v) is not int or not 0 <= v <= 128
                for v in (self.correct, self.gold, self.predicted)
            )
            or self.correct > min(self.gold, self.predicted)
        ):
            raise ValueError("invalid note identity or bounded joint counts")


@dataclass(frozen=True)
class Bounds:
    groups: int
    lower: float | None
    upper: float | None


@dataclass(frozen=True)
class Assessment:
    gates: tuple[tuple[str, bool], ...]
    bounds: Bounds

    @property
    def eligible(self) -> bool:
        return all(value for _, value in self.gates)


def _aligned(parent: Sequence[Note], candidate: Sequence[Note]) -> None:
    if (
        not isinstance(parent, (list, tuple))
        or not isinstance(candidate, (list, tuple))
        or not 1 <= len(parent) <= 100000
        or len(parent) != len(candidate)
        or any(not isinstance(n, Note) for n in (*parent, *candidate))
    ):
        raise ValueError("invalid evaluation population")
    before = tuple((n.identifier, n.group, n.stratum, n.gold) for n in parent)
    after = tuple((n.identifier, n.group, n.stratum, n.gold) for n in candidate)
    if before != after or len({n.identifier for n in parent}) != len(parent):
        raise ValueError("evaluation population identity changed or is duplicated")


def _f1(rows: Sequence[Note]) -> Fraction:
    return Fraction(
        2 * sum(n.correct for n in rows), max(1, sum(n.gold + n.predicted for n in rows))
    )


def _quantile(ordered: list[float], q: float) -> float:
    # Same linear interpolation rule as the usual default numerical quantile.
    at = (len(ordered) - 1) * q
    left = floor(at)
    return ordered[left] + (ordered[left + 1] - ordered[left]) * (at - left)


def _bounds(parent: Sequence[Note], candidate: Sequence[Note], callback: Callable) -> Bounds:
    old, new = defaultdict(list), defaultdict(list)
    for before, after in zip(parent, candidate, strict=True):
        if before.stratum == "fresh:upper" and before.gold:
            old[before.group].append(before)
            new[after.group].append(after)
    names = sorted(old)
    if len(names) < 128:
        return Bounds(len(names), None, None)
    sums = []
    for name in names:
        sums.append(
            tuple(
                sum(getattr(n, field) for n in group)
                for group in (old[name], new[name])
                for field in ("correct", "gold", "predicted")
            )
        )
    differences = []
    for _ in range(1000):
        indices = callback(len(names))
        if (
            not isinstance(indices, (list, tuple))
            or len(indices) != len(names)
            or any(type(i) is not int or not 0 <= i < len(names) for i in indices)
        ):
            raise ValueError("invalid semantic-cluster resampling indices")
        totals = [sum(sums[i][j] for i in indices) for j in range(6)]
        differences.append(
            2 * totals[3] / max(1, totals[4] + totals[5])
            - 2 * totals[0] / max(1, totals[1] + totals[2])
        )
    differences.sort()
    return Bounds(len(names), _quantile(differences, 0.025), _quantile(differences, 0.975))


def assess(
    parent: Sequence[Note],
    candidate: Sequence[Note],
    *,
    complete_coverage: bool,
    resample: Callable[[int], Sequence[int]],
) -> Assessment:
    """Apply the U1 conjunction, including positive-only retention (issue23847).

    A gain on negative notes can inflate aggregate F1. Therefore non-target
    strata must retain BOTH overall F1 and F1 restricted to positive gold notes.
    Relative retention against a zero-positive-F1 or100%-negative-FP parent is
    not an absolute quality guarantee. A final evaluator needs separate targets.
    """
    _aligned(parent, candidate)
    if type(complete_coverage) is not bool or not callable(resample):
        raise ValueError("coverage must be explicit and resampling must be injected")
    old, new = defaultdict(list), defaultdict(list)
    for before, after in zip(parent, candidate, strict=True):
        old[before.stratum].append(before)
        new[after.stratum].append(after)
    gates = [
        ("complete_coverage", complete_coverage),
        ("required_cases", all(label in old for label in _CASES)),
    ]
    for label, previous in old.items():
        actual = new[label]
        positives = [n for n in previous if n.gold]
        if label != "fresh:upper" and positives:
            gates.extend(
                (
                    ("overall:" + label, _f1(actual) >= _f1(previous) - Fraction(1, 100)),
                    (
                        "positive:" + label,
                        _f1([n for n in actual if n.gold]) >= _f1(positives) - Fraction(1, 100),
                    ),
                )
            )
        negatives = [n for n in previous if not n.gold]
        if negatives:
            old_fp = Fraction(sum(n.predicted > 0 for n in negatives), len(negatives))
            new_fp = Fraction(sum(n.predicted > 0 for n in actual if not n.gold), len(negatives))
            gates.append(("negative:" + label, new_fp <= old_fp + Fraction(1, 100)))
    for label in _CASES:
        gates.append(("negative_population:" + label, sum(not n.gold for n in old[label]) >= 128))
    upper, lower = new["fresh:upper"], new["fresh:lower"]
    gates.extend(
        (
            ("uppercase_gain", _f1(upper) >= _f1(old["fresh:upper"]) + Fraction(1, 5)),
            ("uppercase_lower_gap", _f1(upper) >= _f1(lower) - Fraction(1, 20)),
        )
    )
    bounds = _bounds(parent, candidate, resample)
    gates.append(("paired_positive_improvement", bounds.lower is not None and bounds.lower > 0))
    return Assessment(tuple(gates), bounds)
