"""Translate actual per-note DEV scores into the trainer's fixed PoE gate vector.

An exact scorer supplies these counts after byte/semantic validation. The adapter
cannot infer truth, corpus identity or clinical-negative labels from predictions.
Those source/label checks remain prerequisites at the experiment boundary.
"""

from dataclasses import dataclass
from fractions import Fraction

from . import Candidate

GATES = (
    "old_all_f1",
    "old_positive_f1",
    "old_all_negative",
    "fresh_all_negative",
    "old_clinical_negative",
    "fresh_clinical_negative",
)


@dataclass(frozen=True)
class DevelopmentNote:
    identifier: str
    correct: int
    gold: int
    predicted: int
    exact: bool
    clinical_negative: bool

    def __post_init__(self):
        if (
            type(self.identifier) is not str
            or not 1 <= len(self.identifier) <= 256
            or any(
                type(v) is not int or not 0 <= v <= 128
                for v in (self.correct, self.gold, self.predicted)
            )
            or self.correct > min(self.gold, self.predicted)
            or type(self.exact) is not bool
            or type(self.clinical_negative) is not bool
            or (self.exact and not self.correct == self.gold == self.predicted)
            or (self.clinical_negative and self.gold != 0)
        ):
            raise ValueError("invalid independently scored DEV note")


def _population(notes):
    if type(notes) is not tuple or not 1 <= len(notes) <= 100000:
        raise ValueError("invalid DEV population")
    if any(type(n) is not DevelopmentNote for n in notes):
        raise ValueError("invalid DEV score type")
    identifiers = [n.identifier for n in notes]
    if len(set(identifiers)) != len(notes):
        raise ValueError("repeated DEV identity")


def _aligned(parent, current):
    _population(parent)
    _population(current)
    if [(n.identifier, n.gold, n.clinical_negative) for n in parent] != [
        (n.identifier, n.gold, n.clinical_negative) for n in current
    ]:
        raise ValueError("DEV population or reference labels changed")


def _f1(notes):
    denominator = sum(n.gold + n.predicted for n in notes)
    return Fraction(2 * sum(n.correct for n in notes), denominator) if denominator else Fraction(0)


def _negative_retained(parent, current, clinical=False):
    def choose(n):
        return n.clinical_negative if clinical else n.gold == 0

    before = [n for n in parent if choose(n)]
    after = [n for n in current if choose(n)]
    if not before or len(before) != len(after):
        return False
    return Fraction(sum(n.predicted > 0 for n in after), len(after)) <= Fraction(
        sum(n.predicted > 0 for n in before), len(before)
    ) + Fraction(1, 100)


def poe_development(parent_old, parent_fresh, current_old, current_fresh, threshold):
    """One threshold's six retention decisions and original deterministic DEV rank.

    Earlier overall AND positive-only F1 must each retain within one point.
    Four independent negative-population rates must each retain within one point.
    Missing positive/negative populations fail eligibility, never become zero-rate
    successes. The caller freezes five thresholds and passes each Candidate to run.
    """
    if type(threshold) not in (float, int) or not 0 <= threshold <= 1:
        raise ValueError("invalid DEV threshold")
    _aligned(parent_old, current_old)
    _aligned(parent_fresh, current_fresh)
    parent_positive = tuple(n for n in parent_old if n.gold)
    old_positive = tuple(n for n in current_old if n.gold)
    old, fresh = _f1(current_old), _f1(current_fresh)
    positives_present = bool(parent_positive) and any(n.gold for n in current_fresh)
    passed = (
        positives_present and old >= _f1(parent_old) - Fraction(1, 100),
        positives_present and _f1(old_positive) >= _f1(parent_positive) - Fraction(1, 100),
        _negative_retained(parent_old, current_old),
        _negative_retained(parent_fresh, current_fresh),
        _negative_retained(parent_old, current_old, True),
        _negative_retained(parent_fresh, current_fresh, True),
    )
    exact = (
        Fraction(sum(n.exact for n in current_old), len(current_old))
        + Fraction(sum(n.exact for n in current_fresh), len(current_fresh))
    ) / 2
    precision = sum(
        Fraction(sum(n.correct for n in notes), max(1, sum(n.predicted for n in notes)))
        for notes in (current_old, current_fresh)
    )
    return Candidate(
        float(threshold),
        (float((old + fresh) / 2), float(min(old, fresh)), float(exact), float(precision)),
        tuple(zip(GATES, passed, strict=True)),
    )
