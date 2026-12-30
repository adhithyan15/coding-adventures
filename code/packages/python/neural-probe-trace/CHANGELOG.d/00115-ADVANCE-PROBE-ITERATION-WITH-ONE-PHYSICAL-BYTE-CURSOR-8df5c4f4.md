### Advance probe iteration with one physical byte cursor

Compute the oldest slot offset once and advance by one slot width, wrapping at
the retained image boundary. Preserve chronological iteration, mutation
refusals, and the owned fixed-width bitmap bytes.
