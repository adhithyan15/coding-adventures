"""Finite vector-time comparison model for Fidge/Mattern evidence.

The event fixture is synthetic. Its timestamps use the modern merge-then-tick
receive convention in the adjacent paper note; the model does not claim that
every historical presentation used this exact operational convention.
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

from fidge_mattern_vector_experiment_io import confined_relative
from mach_experiment_io import atomic_write_beneath

PROCESS_INDEX = {"A": 0, "B": 1, "C": 2, "D": 3}
BASELINE_VECTORS = {
    "A1": (1, 0, 0, 0),
    "B1": (0, 1, 0, 0),
    "C1": (0, 0, 1, 0),
    "D1": (0, 0, 0, 1),
}
EVENT_IDS = ("A1", "A2", "B1", "B2", "C1", "C2", "D1", "D2")
CAUSAL_EDGES = (
    ("A1", "A2"),
    ("A1", "B1"),
    ("B1", "B2"),
    ("B2", "C2"),
    ("C1", "C2"),
    ("C1", "D2"),
    ("D1", "D2"),
)
REPORT_DIR = (
    Path(__file__).resolve().parents[2]
    / "specs"
    / "data"
    / "papers"
    / "experiments"
    / "fidge-mattern-1988"
)
CODE_ROOT = Path(__file__).resolve().parents[2]
REPORT_NAME = "report.json"
FORMAT = "fidge-mattern-vector-time-experiment/v1"


def _vector(value: object) -> tuple[int, int, int, int]:
    """Validate four nonnegative integer components; booleans are not integers here."""
    if not isinstance(value, (tuple, list)) or len(value) != 4:
        raise ValueError("a vector timestamp must have exactly four coordinates")
    if any(type(component) is not int or component < 0 for component in value):
        raise ValueError("vector timestamp coordinates must be nonnegative integers")
    return tuple(value)  # type: ignore[return-value]


def compare_full(left: object, right: object) -> dict[str, object]:
    """Compare every coordinate pair, even after both signs have been seen."""
    first = _vector(left)
    second = _vector(right)
    less = False
    greater = False
    comparison_probes = 0
    for a, b in zip(first, second, strict=True):
        comparison_probes += 1
        less = less or a < b
        greater = greater or a > b
    if less and greater:
        relation = "concurrent"
    elif less:
        relation = "before"
    elif greater:
        relation = "after"
    else:
        relation = "equal"
    return {"relation": relation, "comparison_probes": comparison_probes}


def compare_short_circuit(left: object, right: object) -> dict[str, object]:
    """Return concurrency as soon as a less and a greater witness both exist."""
    first = _vector(left)
    second = _vector(right)
    less = False
    greater = False
    comparison_probes = 0
    for a, b in zip(first, second, strict=True):
        comparison_probes += 1
        less = less or a < b
        greater = greater or a > b
        if less and greater:
            return {"relation": "concurrent", "comparison_probes": comparison_probes}
    if less:
        relation = "before"
    elif greater:
        relation = "after"
    else:
        relation = "equal"
    return {"relation": relation, "comparison_probes": comparison_probes}


def enumerate_interleavings():
    """Yield every topological ordering of the fixed eight-event DAG once."""
    predecessors = {event_id: set() for event_id in EVENT_IDS}
    for before, after in CAUSAL_EDGES:
        predecessors[after].add(before)

    def visit(done: tuple[str, ...]):
        if len(done) == len(EVENT_IDS):
            yield done
            return
        completed = set(done)
        for event_id in EVENT_IDS:
            if event_id not in completed and predecessors[event_id] <= completed:
                yield from visit(done + (event_id,))

    yield from visit(())


def vectors_for_interleaving(order: object) -> dict[str, tuple[int, int, int, int]]:
    """Execute local, send, and receive events in one legal event order."""
    if not isinstance(order, (tuple, list)) or len(order) != len(EVENT_IDS):
        raise ValueError("an interleaving must contain all eight event IDs")
    if any(type(event_id) is not str for event_id in order) or set(order) != set(
        EVENT_IDS
    ):
        raise ValueError("an interleaving must contain each event ID exactly once")
    positions = {event_id: position for position, event_id in enumerate(order)}
    if any(positions[before] >= positions[after] for before, after in CAUSAL_EDGES):
        raise ValueError("interleaving violates a local or matched-message edge")

    clocks = {process: [0, 0, 0, 0] for process in PROCESS_INDEX}
    messages: dict[str, tuple[int, int, int, int]] = {}
    result: dict[str, tuple[int, int, int, int]] = {}

    def tick(process: str) -> None:
        clocks[process][PROCESS_INDEX[process]] += 1

    def receive(process: str, message: str) -> None:
        if message not in messages:
            raise ValueError(f"receive for {message} has no prior send")
        clocks[process] = [
            max(current, incoming)
            for current, incoming in zip(
                clocks[process], messages[message], strict=True
            )
        ]
        tick(process)

    for event_id in order:
        process = event_id[0]
        if event_id == "A1":
            tick("A")
            messages["mAB"] = tuple(clocks["A"])
        elif event_id == "A2":
            tick("A")
        elif event_id == "B1":
            receive("B", "mAB")
        elif event_id == "B2":
            tick("B")
            messages["mBC"] = tuple(clocks["B"])
        elif event_id == "C1":
            tick("C")
            messages["mCD"] = tuple(clocks["C"])
        elif event_id == "C2":
            receive("C", "mBC")
        elif event_id == "D1":
            tick("D")
        elif event_id == "D2":
            receive("D", "mCD")
        else:
            raise ValueError(f"unknown fixture event: {event_id}")
        result[event_id] = tuple(clocks[process])
    return result


def _graph_relation(left_id: str, right_id: str) -> str:
    """Compute causal order by graph traversal without reading clock values."""
    if left_id == right_id:
        return "equal"
    successors: dict[str, list[str]] = {}
    for before, after in CAUSAL_EDGES:
        successors.setdefault(before, []).append(after)

    def reaches(start: str, target: str) -> bool:
        pending = list(successors.get(start, ()))
        seen: set[str] = set()
        while pending:
            event_id = pending.pop()
            if event_id == target:
                return True
            if event_id not in seen:
                seen.add(event_id)
                pending.extend(successors.get(event_id, ()))
        return False

    if reaches(left_id, right_id):
        return "before"
    if reaches(right_id, left_id):
        return "after"
    return "concurrent"


def _pair_record(
    left_id: str,
    right_id: str,
    left: tuple[int, ...],
    right: tuple[int, ...],
    graph_relation: str,
    scope: str,
) -> dict[str, object]:
    full = compare_full(left, right)
    short = compare_short_circuit(left, right)
    if full["relation"] != graph_relation or short["relation"] != graph_relation:
        raise ValueError(
            f"vector comparison disagrees with graph for {left_id}/{right_id}"
        )
    return {
        "left_event": left_id,
        "right_event": right_id,
        "scope": scope,
        "source_label": "Synthetic comparison fixture: BENIGN_FIDGE_SENTINEL",
        "left_vector": list(left),
        "right_vector": list(right),
        "graph_relation": graph_relation,
        "full": full,
        "short_circuit": short,
        "saved_comparison_probes": full["comparison_probes"]
        - short["comparison_probes"],
    }


def _baseline_records() -> tuple[list[dict[str, object]], dict[str, int]]:
    rows: list[dict[str, object]] = []
    full_pairs = short_pairs = 0
    for left_id, left in BASELINE_VECTORS.items():
        for right_id, right in BASELINE_VECTORS.items():
            relation = "equal" if left_id == right_id else "concurrent"
            row = _pair_record(left_id, right_id, left, right, relation, "baseline")
            rows.append(row)
            full_pairs += row["full"]["comparison_probes"]
            short_pairs += row["short_circuit"]["comparison_probes"]
    return rows, {
        "ordered_pairs": len(rows),
        "full_comparison_probes": full_pairs,
        "short_circuit_comparison_probes": short_pairs,
        "saved_comparison_probes": full_pairs - short_pairs,
    }


def _causal_records() -> dict[str, object]:
    schedules = tuple(enumerate_interleavings())
    if len(schedules) != 407 or len(set(schedules)) != 407:
        raise ValueError("fixed DAG must enumerate 407 unique interleavings")
    canonical_vectors = vectors_for_interleaving(schedules[0])
    for order in schedules[1:]:
        if vectors_for_interleaving(order) != canonical_vectors:
            raise ValueError("a legal interleaving changed a causal timestamp")

    relation_counts = {"equal": 0, "before": 0, "after": 0, "concurrent": 0}
    full_per_schedule = short_per_schedule = 0
    pair_rows: list[dict[str, object]] = []
    for left_id in EVENT_IDS:
        for right_id in EVENT_IDS:
            relation = _graph_relation(left_id, right_id)
            row = _pair_record(
                left_id,
                right_id,
                canonical_vectors[left_id],
                canonical_vectors[right_id],
                relation,
                "causal-fixture",
            )
            pair_rows.append(row)
            relation_counts[relation] += 1
            full_per_schedule += row["full"]["comparison_probes"]
            short_per_schedule += row["short_circuit"]["comparison_probes"]

    return {
        "process_count": 4,
        "event_ids": list(EVENT_IDS),
        "edges": [{"before": before, "after": after} for before, after in CAUSAL_EDGES],
        "linear_extensions": len(schedules),
        "ordered_pairs_per_schedule": len(pair_rows),
        "relation_counts_per_schedule": relation_counts,
        "full_comparison_probes_per_schedule": full_per_schedule,
        "short_circuit_comparison_probes_per_schedule": short_per_schedule,
        "saved_comparison_probes_per_schedule": full_per_schedule - short_per_schedule,
        "aggregate_full_comparison_probes": full_per_schedule * len(schedules),
        "aggregate_short_circuit_comparison_probes": short_per_schedule
        * len(schedules),
        "aggregate_saved_comparison_probes": (full_per_schedule - short_per_schedule)
        * len(schedules),
        "canonical_vectors": {
            event_id: list(canonical_vectors[event_id]) for event_id in EVENT_IDS
        },
        "event_pair_rows": pair_rows,
    }


def _adversarial_controls() -> list[dict[str, object]]:
    """Mutate only clock-model inputs while the DAG oracle remains unchanged."""
    vectors = vectors_for_interleaving(next(enumerate_interleavings()))
    cases = (
        (
            "omitted-transitive-message-merge",
            "A1",
            "C2",
            {"C2": (0, 0, 2, 0)},
        ),
        ("stale-local-successor", "A1", "A2", {"A2": vectors["A1"]}),
        (
            "reversed-local-predecessor",
            "A1",
            "A2",
            {"A1": vectors["A2"], "A2": vectors["A1"]},
        ),
        (
            "single-coordinate-perturbation",
            "A1",
            "A2",
            {"A2": (0, 0, 0, 0)},
        ),
        (
            "equal-vector-distinct-ids",
            "A1",
            "C1",
            {"C1": vectors["A1"]},
        ),
    )
    controls: list[dict[str, object]] = []
    for control_id, left_id, right_id, replacements in cases:
        changed = dict(vectors)
        changed.update(replacements)
        graph_relation = _graph_relation(left_id, right_id)
        full = compare_full(changed[left_id], changed[right_id])
        short = compare_short_circuit(changed[left_id], changed[right_id])
        controls.append(
            {
                "control_id": control_id,
                "left_event": left_id,
                "right_event": right_id,
                "graph_relation": graph_relation,
                "mutated_vector_relation": full["relation"],
                "full_disagrees_with_graph": full["relation"] != graph_relation,
                "short_disagrees_with_graph": short["relation"] != graph_relation,
            }
        )
    # Deliberately incorrect comparator: stop after the first nonzero sign,
    # even though a later coordinate may supply the opposite witness.
    left_id, right_id = "C1", "D1"
    left, right = BASELINE_VECTORS[left_id], BASELINE_VECTORS[right_id]
    probes = 0
    observed = "equal"
    for a, b in zip(left, right, strict=True):
        probes += 1
        if a < b:
            observed = "before"
            break
        if a > b:
            observed = "after"
            break
    graph_relation = "concurrent"
    controls.append(
        {
            "control_id": "single-sign-early-return",
            "control_kind": "incorrect-comparator",
            "left_event": left_id,
            "right_event": right_id,
            "graph_relation": graph_relation,
            "mutated_vector_relation": observed,
            "probe_depth": probes,
            "comparator_disagrees_with_graph": observed != graph_relation,
        }
    )
    return controls


def render_report() -> bytes:
    """Render deterministic synthetic observations; no historical bytes are read."""
    baseline_rows, baseline_counts = _baseline_records()
    causal_summary = _causal_records()
    early_matrix_row = next(
        row
        for row in baseline_rows
        if (row["left_event"], row["right_event"]) == ("A1", "B1")
    )
    late_matrix_row = next(
        row
        for row in baseline_rows
        if (row["left_event"], row["right_event"]) == ("C1", "D1")
    )
    early_ab = {"witness_id": "early_ab", **early_matrix_row}
    late_cd = {"witness_id": "late_cd", **late_matrix_row}
    report = {
        "format": FORMAT,
        "fixture": "four-process-vector-time/v1",
        "historical_source_policy": "citation-metadata-only; synthetic events only",
        "comparison_policy": {
            "full": "all four coordinate pairs",
            "short_circuit": "stop after both less and greater witnesses",
            "comparison_probe_unit": (
                "one coordinate-pair relation probe after common four-value validation"
            ),
        },
        "baseline": {
            "vectors": {
                event_id: list(vector) for event_id, vector in BASELINE_VECTORS.items()
            },
            **baseline_counts,
            "ordered_pair_rows": baseline_rows,
        },
        "causal_fixture": causal_summary,
        "adversarial_controls": _adversarial_controls(),
        "witnesses": {"early_ab": early_ab, "late_cd": late_cd},
        "claims": [
            {
                "claim_id": "short_circuit_saves_for_every_concurrent_pair",
                "value": False,
                "counterexample_pair": ["C1", "D1"],
                "graph_relation": late_cd["graph_relation"],
                "saved_comparison_probes": late_cd["saved_comparison_probes"],
            },
            {
                "claim_id": "short_circuit_saves_two_for_early_ab_pair",
                "value": True,
                "witness_pair": ["A1", "B1"],
                "graph_relation": early_ab["graph_relation"],
                "saved_comparison_probes": early_ab["saved_comparison_probes"],
            },
        ],
        "limitations": [
            "coordinate-pair comparison counts are not runtime benchmarks",
            "the event graph oracle is separate from vector timestamps",
            "the fixture does not claim physical-time or production-system behavior",
        ],
    }
    return (
        json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    ).encode("utf-8")


def write_report(
    output_dir: Path = REPORT_DIR, *, trusted_root: Path = CODE_ROOT
) -> tuple[Path, Path, str]:
    """Atomically write the report and an immutable digest-addressed byte copy."""
    report = render_report()
    digest = hashlib.sha256(report).hexdigest()
    output_dir = Path(output_dir)
    root, relative = confined_relative(Path(trusted_root), output_dir)
    report_relative = relative / REPORT_NAME
    snapshot_relative = relative / "snapshots" / "sha256" / digest
    atomic_write_beneath(root, snapshot_relative, report)
    atomic_write_beneath(root, report_relative, report)
    return root / report_relative, root / snapshot_relative, digest
