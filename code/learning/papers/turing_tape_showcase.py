"""Run two host dispatchers over the same bounded model of a Turing tape."""

from __future__ import annotations

import json
import sys
from dataclasses import asdict, dataclass

BLANK = "_"


@dataclass(frozen=True)
class Transition:
    state: str
    read: str
    write: str
    move: int
    target: str


@dataclass(frozen=True)
class Description:
    initial: str
    rows: tuple[Transition, ...]


@dataclass(frozen=True)
class Step:
    state: str
    head: int
    read: str
    write: str
    next_state: str
    next_head: int


@dataclass(frozen=True)
class TapeResult:
    steps: tuple[Step, ...]
    tape: tuple[tuple[int, str], ...]
    visited_cells: int
    stop: str


@dataclass(frozen=True)
class DispatchCost:
    row_comparisons: int
    index_lookups: int
    index_build_rows: int
    index_bytes: int


def parse_description(encoded: str) -> Description:
    """Use the same ordered rows as data for both host implementations."""
    document = json.loads(encoded)
    if not isinstance(document, dict) or set(document) != {"initial", "rows"}:
        raise ValueError("expected an initial state and transition rows")
    initial, rows = document["initial"], document["rows"]
    if not isinstance(initial, str) or not initial or not isinstance(rows, list):
        raise ValueError("expected a nonempty state and a list of rows")

    transitions = []
    seen = set()
    for row in rows:
        if not isinstance(row, list) or len(row) != 5:
            raise ValueError("each row must have five fields")
        state, scanned, written, move, target = row
        if not (
            isinstance(state, str)
            and state
            and isinstance(target, str)
            and target
            and isinstance(scanned, str)
            and len(scanned) == 1
            and isinstance(written, str)
            and len(written) == 1
            and type(move) is int
            and move in (-1, 0, 1)
        ):
            raise ValueError("invalid state, symbol, or movement in transition row")
        key = (state, scanned)
        if key in seen:
            raise ValueError("duplicate state and scanned symbol")
        seen.add(key)
        transitions.append(Transition(state, scanned, written, move, target))
    return Description(initial, tuple(transitions))


def run(
    description: Description, initial_tape: str, step_limit: int, *, indexed: bool
) -> tuple[TapeResult, DispatchCost]:
    """Keep transition selection separate from the movement and tape updates."""
    if step_limit < 0:
        raise ValueError("step limit must be nonnegative")
    index = (
        {(row.state, row.read): row for row in description.rows} if indexed else None
    )
    tape = {cell: symbol for cell, symbol in enumerate(initial_tape) if symbol != BLANK}
    head = 0
    state = description.initial
    visited = {head}
    trace = []
    row_comparisons = 0
    index_lookups = 0
    stop = "step limit"
    for _ in range(step_limit):
        scanned = tape.get(head, BLANK)
        if index is None:
            transition = None
            for row in description.rows:
                row_comparisons += 1
                if (row.state, row.read) == (state, scanned):
                    transition = row
                    break
        else:
            index_lookups += 1
            transition = index.get((state, scanned))
        if transition is None:
            stop = "no transition"
            break
        if transition.write == BLANK:
            tape.pop(head, None)
        else:
            tape[head] = transition.write
        next_head = head + transition.move
        trace.append(
            Step(state, head, scanned, transition.write, transition.target, next_head)
        )
        visited.add(next_head)
        state, head = transition.target, next_head

    result = TapeResult(tuple(trace), tuple(sorted(tape.items())), len(visited), stop)
    if index is None:
        return result, DispatchCost(row_comparisons, 0, 0, 0)
    # Rows are shared with the description. Only the extra map and keys are counted.
    index_bytes = sys.getsizeof(index) + sum(sys.getsizeof(key) for key in index)
    return result, DispatchCost(0, index_lookups, len(index), index_bytes)


def compare(
    description: Description, initial_tape: str, step_limit: int
) -> tuple[TapeResult, DispatchCost, DispatchCost]:
    baseline, scan_cost = run(description, initial_tape, step_limit, indexed=False)
    indexed, index_cost = run(description, initial_tape, step_limit, indexed=True)
    if baseline != indexed:
        raise RuntimeError("dispatchers disagree on the tape execution")
    return baseline, scan_cost, index_cost


def report() -> dict:
    """Make both dispatch costs and tape motion visible on reproducible inputs."""
    extensions = []
    active = [("scan", "1", "1", 1, "scan"), ("scan", BLANK, "1", 1, "done")]
    for row_count in (4, 32, 128):
        other = [(f"unused_{i}", "1", "1", -1, "done") for i in range(row_count - 2)]
        for position, rows in (("first", active + other), ("last", other + active)):
            machine = parse_description(json.dumps({"initial": "scan", "rows": rows}))
            tape, scan, index = compare(machine, "1" * 128, 140)
            extensions.append(
                {
                    "rows": row_count,
                    "active_rows": position,
                    "head_moves": sum(
                        step.head != step.next_head for step in tape.steps
                    ),
                    "visited_cells": tape.visited_cells,
                    "nonblank_cells": len(tape.tape),
                    "stop": tape.stop,
                    "row_comparisons": scan.row_comparisons,
                    "index_lookups": index.index_lookups,
                    "index_build_rows": index.index_build_rows,
                    "index_bytes": index.index_bytes,
                }
            )

    erase_and_revisit = parse_description(
        '{"initial":"erase","rows":[["erase","1","_",-1,"mark"],'
        '["mark","_","0",1,"inspect"],["inspect","_","_",0,"done"]]}'
    )
    tape, _, _ = compare(erase_and_revisit, "1", 10)
    bounded_prefix, _, _ = compare(erase_and_revisit, "1", 2)
    return {
        "unary_extension": extensions,
        "erase_and_revisit": asdict(tape),
        "bounded_prefix": asdict(bounded_prefix),
    }


if __name__ == "__main__":
    print(json.dumps(report(), indent=2))
