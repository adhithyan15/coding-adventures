# Ambiguity capacity and comparison charges

The derivation check now charges the minimum initial vector capacity plus
threefold growth headroom, including simultaneous old/new buffers during a
relocating reserve. A regression checks actual retained and possible relocation
capacity across small and growing vectors.

Closure merges charge obligation and slot comparisons before executing them,
and stop at a duplicate or the two-arrival cap. Exhaustion remains not analysed.
These resolve two medium findings from the independent extraction review.
