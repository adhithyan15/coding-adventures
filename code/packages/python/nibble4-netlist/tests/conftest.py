"""Shared helpers: cell counting and a read/drive wrapper around HnlSimulator."""

from __future__ import annotations

from gate_netlist_format import Netlist


def cell_counts(nl: Netlist) -> dict[str, int]:
    return dict(sorted(nl.stats().cell_counts.items()))


def assert_valid(nl: Netlist) -> None:
    report = nl.validate()
    assert report.ok, report.errors
