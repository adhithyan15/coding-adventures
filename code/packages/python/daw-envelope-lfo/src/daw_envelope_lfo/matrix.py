"""Acyclic modulation routing matrix with iterative Kahn cycle detection (`DAW01`)."""

from __future__ import annotations

import math
from collections import deque
from collections.abc import Sequence
from dataclasses import dataclass

from daw_envelope_lfo.error import (
    MAX_MOD_NODES,
    MAX_MOD_ROUTES,
    U16_MAX,
    EnvelopeLfoError,
    _flush_denormal_unchecked,
    validate_finite,
    validate_int_range,
)


@dataclass(frozen=True, slots=True)
class ModRoute:
    """A directed modulation route from ``source`` node to ``target`` node."""

    source: int
    target: int
    depth: float
    bipolar: bool = True


class ModulationMatrix:
    """Directed acyclic modulation matrix evaluated iteratively in topological order."""

    def __init__(self, node_count: int) -> None:
        if isinstance(node_count, bool) or not isinstance(node_count, int):
            raise EnvelopeLfoError.out_of_range(
                "node_count", "node_count must be an integer"
            )
        if node_count <= 0:
            raise EnvelopeLfoError.out_of_range(
                "node_count", "node_count must be >= 1"
            )
        if node_count > MAX_MOD_NODES:
            raise EnvelopeLfoError.limit_exceeded(
                "MAX_MOD_NODES", node_count, MAX_MOD_NODES
            )
        self._node_count: int = node_count
        self._routes: list[ModRoute] = []
        self._topo_order: list[int] = list(range(node_count))
        self._outgoing: list[list[int]] = [[] for _ in range(node_count)]

    def node_count(self) -> int:
        """Return number of modulation nodes in this matrix."""
        return self._node_count

    def routes(self) -> list[ModRoute]:
        """Return copy of currently registered modulation routes."""
        return list(self._routes)

    def topological_order(self) -> list[int]:
        """Return copy of cached topological evaluation order."""
        return list(self._topo_order)

    def clear(self) -> None:
        """Remove all routes and reset topological order to ``0..node_count``."""
        self._routes.clear()
        for adj in self._outgoing:
            adj.clear()
        self._topo_order = list(range(self._node_count))

    def add_route(self, route: ModRoute) -> None:
        """Add a modulation route after verifying bounds, finiteness, and acyclicity."""
        if not isinstance(route, ModRoute):
            raise EnvelopeLfoError.out_of_range("route", "expected ModRoute")
        if len(self._routes) >= MAX_MOD_ROUTES:
            raise EnvelopeLfoError.limit_exceeded(
                "MAX_MOD_ROUTES", len(self._routes) + 1, MAX_MOD_ROUTES
            )
        src = validate_int_range("source", route.source, 0, U16_MAX)
        dst = validate_int_range("target", route.target, 0, U16_MAX)
        if src >= self._node_count:
            raise EnvelopeLfoError.out_of_range(
                "source", f"node {src} >= node_count {self._node_count}"
            )
        if dst >= self._node_count:
            raise EnvelopeLfoError.out_of_range(
                "target", f"node {dst} >= node_count {self._node_count}"
            )
        if not isinstance(route.bipolar, bool):
            raise EnvelopeLfoError.out_of_range("bipolar", "expected bool")
        depth = validate_finite("depth", route.depth)
        clamped_depth = _flush_denormal_unchecked(min(max(depth, -1.0), 1.0))
        if src == dst:
            raise EnvelopeLfoError.cycle_detected(src, dst)

        clean_route = ModRoute(
            source=src, target=dst, depth=clamped_depth, bipolar=route.bipolar
        )
        candidate_routes = [*self._routes, clean_route]
        result = self._kahn_toposort(self._node_count, candidate_routes)
        if result is None:
            raise EnvelopeLfoError.cycle_detected(src, dst)
        order, outgoing = result
        self._routes = candidate_routes
        self._topo_order = order
        self._outgoing = outgoing

    @staticmethod
    def _kahn_toposort(
        node_count: int, routes: list[ModRoute]
    ) -> tuple[list[int], list[list[int]]] | None:
        """Iterative Kahn's algorithm returning ``(order, outgoing)`` or ``None``."""
        in_degree = [0] * node_count
        outgoing: list[list[int]] = [[] for _ in range(node_count)]
        for idx, route in enumerate(routes):
            outgoing[route.source].append(idx)
            in_degree[route.target] += 1

        queue: deque[int] = deque(
            node for node, deg in enumerate(in_degree) if deg == 0
        )
        order: list[int] = []
        while queue:
            u = queue.popleft()
            order.append(u)
            for route_idx in outgoing[u]:
                v = routes[route_idx].target
                in_degree[v] -= 1
                if in_degree[v] == 0:
                    queue.append(v)

        if len(order) == node_count:
            return order, outgoing
        return None

    def evaluate(
        self, base_values: Sequence[float], out_values: list[float]
    ) -> None:
        """Evaluate the acyclic modulation graph iteratively in topological order."""
        if isinstance(base_values, str | bytes | bytearray) or not isinstance(
            base_values, Sequence
        ):
            raise EnvelopeLfoError.out_of_range(
                "base_values", "expected a sequence of floats"
            )
        if not isinstance(out_values, list):
            raise EnvelopeLfoError.out_of_range(
                "out_values", "out_values must be a mutable list"
            )
        if len(base_values) != self._node_count:
            raise EnvelopeLfoError.out_of_range(
                "base_values",
                f"expected {self._node_count} entries, got {len(base_values)}",
            )
        if len(out_values) != self._node_count:
            raise EnvelopeLfoError.out_of_range(
                "out_values",
                f"expected {self._node_count} entries, got {len(out_values)}",
            )

        staged = [
            _flush_denormal_unchecked(
                min(max(validate_finite("base_values", val), -1.0), 1.0)
            )
            for val in base_values
        ]

        for src_idx in self._topo_order:
            clamped_node = _flush_denormal_unchecked(
                min(max(staged[src_idx], -1.0), 1.0)
            )
            staged[src_idx] = clamped_node

            for route_idx in self._outgoing[src_idx]:
                route = self._routes[route_idx]
                eff_src = (
                    clamped_node
                    if route.bipolar
                    else min(max(clamped_node, 0.0), 1.0)
                )
                dst_idx = route.target
                updated = staged[dst_idx] + eff_src * route.depth
                if not math.isfinite(updated):
                    raise EnvelopeLfoError.non_finite_output()
                staged[dst_idx] = _flush_denormal_unchecked(
                    min(max(updated, -1.0), 1.0)
                )

        for i in range(self._node_count):
            out_values[i] = staged[i]
