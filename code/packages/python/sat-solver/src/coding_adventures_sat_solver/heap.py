"""The VSIDS priority queue: an indexed binary max-heap of variables.

The solver wants "the unassigned variable with the highest activity" many
thousands of times.  A binary heap gives that in ``O(log n)``; the extra
``_position`` table lets it move a variable up when its activity is bumped
without searching for it.

``activity`` is the solver's own list, shared by reference: the solver changes
scores, then calls :meth:`VarHeap.update`.  Multiplying *every* score by the
same factor (rescaling) keeps the order, so needs no update.
"""

from __future__ import annotations


class VarHeap:
    """Max-heap of variable indices keyed by ``activity[var]``."""

    def __init__(self, activity: list[float]) -> None:
        self._activity = activity
        self._heap: list[int] = []
        self._position: list[int] = []  # var -> index in _heap, or -1

    def __len__(self) -> int:
        return len(self._heap)

    def insert(self, var: int) -> None:
        """Add ``var`` (a no-op if it is already queued)."""
        while len(self._position) <= var:
            self._position.append(-1)
        if self._position[var] == -1:
            self._position[var] = len(self._heap)
            self._heap.append(var)
            self._up(self._position[var])

    def update(self, var: int) -> None:
        """Restore heap order after ``activity[var]`` increased."""
        if self._position[var] != -1:
            self._up(self._position[var])

    def pop(self) -> int:
        """Remove and return the most active variable (heap must be non-empty)."""
        heap = self._heap
        top = heap[0]
        last = heap.pop()
        self._position[top] = -1
        if heap:
            heap[0] = last
            self._position[last] = 0
            self._down(0)
        return top

    def _up(self, index: int) -> None:
        heap, position, activity = self._heap, self._position, self._activity
        var = heap[index]
        score = activity[var]
        while index > 0:
            parent = (index - 1) >> 1
            if activity[heap[parent]] >= score:
                break
            heap[index] = heap[parent]
            position[heap[index]] = index
            index = parent
        heap[index] = var
        position[var] = index

    def _down(self, index: int) -> None:
        heap, position, activity = self._heap, self._position, self._activity
        size = len(heap)
        var = heap[index]
        score = activity[var]
        while 2 * index + 1 < size:
            child = 2 * index + 1
            right = child + 1
            if right < size and activity[heap[right]] > activity[heap[child]]:
                child = right
            if score >= activity[heap[child]]:
                break
            heap[index] = heap[child]
            position[heap[index]] = index
            index = child
        heap[index] = var
        position[var] = index
