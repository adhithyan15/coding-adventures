### Scrub occupied probe ring slots on reset

Reset skips the already-zero suffix of a partial ring, still writes the
canonical empty header, and invalidates suspended iterators.
