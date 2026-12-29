"""Post-selection evidence audit, with no model loading, search or promotion API.

The application verifies original texts, citations, gold, selected-weight hashes
and measurement provenance. This core checks the supplied closed evidence matrix;
it does not make a dishonest provider truthful or implement one-shot TEST I/O.
"""

import re
from dataclasses import dataclass
from math import isfinite

from . import Assessment, _aligned, _f1, _quantile, assess

_CASES = ("fresh:original", "fresh:lower", "fresh:upper", "fresh:mixed")
_HASH = re.compile("[0-9a-f]{64}")


@dataclass(frozen=True)
class Ticket:
    weights: str
    strict_selection: str
    training_complete: str
    data: str
    protocol: str
    historical_strata: tuple[str, ...]

    def __post_init__(self):
        if (
            any(
                type(h) is not str or not _HASH.fullmatch(h)
                for h in (
                    self.weights,
                    self.strict_selection,
                    self.training_complete,
                    self.data,
                    self.protocol,
                )
            )
            or type(self.historical_strata) is not tuple
            or not 1 <= len(self.historical_strata) <= 128
            or any(
                type(s) is not str or not s.startswith("old:") or len(s) > 256
                for s in self.historical_strata
            )
            or len(set(self.historical_strata)) != len(self.historical_strata)
        ):
            raise ValueError("incomplete frozen final-evaluation ticket")


@dataclass(frozen=True)
class Audit:
    identifier: str
    raw_citations: bool
    grounded_citations: bool
    boundary_checked: bool
    labels_checked: bool
    confidence_checked: bool


@dataclass(frozen=True)
class Resources:
    parent_architecture: str
    candidate_architecture: str
    parent_parameters: int
    candidate_parameters: int
    parent_tensor_bytes: int
    candidate_tensor_bytes: int
    candidate_weight_bytes: int
    parent_seconds: tuple[float, ...]
    candidate_seconds: tuple[float, ...]
    warmups: int
    original_requirements_verified: bool


@dataclass(frozen=True)
class FinalAudit:
    assessment: Assessment
    diagnostics: tuple[tuple[str, bool], ...]

    @property
    def eligible(self):
        """Component checks only; never full finisher or promotion authority."""
        return self.assessment.eligible

    @property
    def gates(self):
        return self.assessment.gates


def _resources(e):
    if type(e) is not Resources:
        raise ValueError("resource evidence is required")
    if (
        any(
            type(h) is not str or not _HASH.fullmatch(h)
            for h in (e.parent_architecture, e.candidate_architecture)
        )
        or any(
            type(v) is not int or not 1 <= v <= 2**31
            for v in (
                e.parent_parameters,
                e.candidate_parameters,
                e.parent_tensor_bytes,
                e.candidate_tensor_bytes,
                e.candidate_weight_bytes,
            )
        )
        or type(e.warmups) is not int
        or type(e.original_requirements_verified) is not bool
    ):
        raise ValueError("invalid resource identity or size evidence")
    for samples in (e.parent_seconds, e.candidate_seconds):
        if (
            type(samples) is not tuple
            or len(samples) != 240
            or any(
                type(t) not in (float, int) or not 0 < t <= 120 or not isfinite(t) for t in samples
            )
        ):
            raise ValueError("exactly240 bounded paired timing samples are required")
    before, after = sorted(e.parent_seconds), sorted(e.candidate_seconds)
    return (
        ("architecture_schema_decoder", e.parent_architecture == e.candidate_architecture),
        ("same_parameter_count", e.parent_parameters == e.candidate_parameters),
        ("same_tensor_bytes", e.parent_tensor_bytes == e.candidate_tensor_bytes),
        (
            "weight_budget",
            e.candidate_weight_bytes <= 32 * 1024 * 1024
            and e.candidate_tensor_bytes <= 32 * 1024 * 1024,
        ),
        ("parameter_budget", e.candidate_parameters <= 8 * 1024 * 1024),
        ("eight_warmups", e.warmups == 8),
        ("diagnostic:paired_p50_nonregression", _quantile(after, 0.5) <= _quantile(before, 0.5)),
        ("diagnostic:paired_p95_nonregression", _quantile(after, 0.95) <= _quantile(before, 0.95)),
        ("original_requirements_verified", e.original_requirements_verified),
    )


def audit_final_evidence(
    ticket,
    observed_weights,
    raw_parent,
    raw_candidate,
    grounded_parent,
    grounded_candidate,
    audits,
    resources,
    *,
    resample,
):
    """Check one already-selected candidate; no alternative/checkpoint can be chosen.

    Raw U1 criteria retain their original strict positive bootstrap target.
    Grounded and paired-latency comparisons are diagnostics, not invented new
    post-training acceptance criteria. The independent application must verify
    every original pipeline/resource requirement before any final acceptance.
    """
    if (
        type(ticket) is not Ticket
        or type(observed_weights) is not str
        or not _HASH.fullmatch(observed_weights)
    ):
        raise ValueError("selected-weight identity must be explicit")
    resource_evidence = _resources(resources)
    diagnostics = [(k, v) for k, v in resource_evidence if k.startswith("diagnostic:")]
    resource_gates = [(k, v) for k, v in resource_evidence if not k.startswith("diagnostic:")]
    _aligned(raw_parent, raw_candidate)
    _aligned(raw_parent, grounded_parent)
    _aligned(raw_parent, grounded_candidate)
    if (
        type(audits) is not tuple
        or len(audits) != len(raw_parent)
        or any(type(a) is not Audit for a in audits)
    ):
        raise ValueError("complete independent per-note audits required")
    for n, a in zip(raw_parent, audits, strict=True):
        if (
            type(a.identifier) is not str
            or a.identifier != n.identifier
            or any(
                type(getattr(a, k)) is not bool
                for k in (
                    "raw_citations",
                    "grounded_citations",
                    "boundary_checked",
                    "labels_checked",
                    "confidence_checked",
                )
            )
        ):
            raise ValueError("audit population or flags differ")
    expected = set(ticket.historical_strata) | set(_CASES)
    labels = {n.stratum for n in raw_parent}
    gates = [
        ("selected_weights_match", observed_weights == ticket.weights),
        ("exact_frozen_strata", labels == expected),
    ]
    for label in _CASES:
        notes = [n for n in raw_parent if n.stratum == label]
        positives = [n for n in notes if n.gold]
        negatives = [n for n in notes if not n.gold]
        p = {n.group for n in positives}
        q = {n.group for n in negatives}
        gates.append(
            (
                "paired_population:" + label,
                len(positives) == len(p) == 512 and len(negatives) == len(q) == 128 and not p & q,
            )
        )
    # All case forms must refer to exactly the same underlying positive/negative scenarios.
    groups = [
        {(n.group, bool(n.gold)) for n in raw_parent if n.stratum == label} for label in _CASES
    ]
    gates.append(("same_case_scenarios", all(g == groups[0] for g in groups)))
    raw = assess(raw_parent, raw_candidate, complete_coverage=True, resample=resample)
    gates.extend(("raw:" + k, v) for k, v in raw.gates)
    from fractions import Fraction

    for label in sorted(expected):
        old = [n for n in grounded_parent if n.stratum == label]
        new = [n for n in grounded_candidate if n.stratum == label]
        positive = [n for n in old if n.gold]
        current = [n for n in new if n.gold]
        gates.append(("grounded_population:" + label, bool(old)))
        if positive:
            diagnostics.append(
                (
                    "diagnostic:grounded_positive:" + label,
                    _f1(current) >= _f1(positive) - Fraction(1, 100),
                )
            )
        negatives = [n for n in old if not n.gold]
        if negatives:
            diagnostics.append(
                (
                    "diagnostic:grounded_negative:" + label,
                    Fraction(sum(n.predicted > 0 for n in new if not n.gold), len(negatives))
                    <= Fraction(sum(n.predicted > 0 for n in negatives), len(negatives))
                    + Fraction(1, 100),
                )
            )
    for name in (
        "raw_citations",
        "grounded_citations",
        "boundary_checked",
        "labels_checked",
        "confidence_checked",
    ):
        gates.append((name, all(getattr(a, name) for a in audits)))
    gates.extend(resource_gates)
    return FinalAudit(Assessment(tuple(gates), raw.bounds), tuple(diagnostics))
