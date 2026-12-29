"""Closed Part descriptors over explicit identifier-only resource streams.

This value/stream adapter never selects a filesystem or SDK. The provider may be
memory, immutable objects or an explicit native implementation. ``fetch`` still
owns complete SHA/length/EOF verification before any model decoding.
"""

from contextlib import contextmanager

from . import CHUNK_BYTES, Part


class PartStreamReader:
    """Delegate registered immutable Parts and repartition bounded chunks."""

    def __init__(self, parts, *, resources):
        if (
            type(parts) is not tuple
            or not 1 <= len(parts) <= 48
            or any(type(p) is not Part for p in parts)
            or len({p.name for p in parts}) != len(parts)
            or not callable(getattr(resources, "open", None))
        ):
            raise ValueError("closed Parts and explicit identifier streams required")
        self._parts = {p.name: p for p in parts}
        self._resources = resources

    @contextmanager
    def open(self, part):
        if type(part) is not Part or self._parts.get(part.name) != part:
            raise ValueError("Part is outside the exact immutable resource grant")
        completed = False
        with self._resources.open(part.name) as chunks:

            def bounded():
                for count, chunk in enumerate(chunks, 1):
                    if count > 65536 or type(chunk) is not bytes or not 1 <= len(chunk) <= 1048576:
                        raise ValueError("invalid underlying resource chunk population")
                    for offset in range(0, len(chunk), CHUNK_BYTES):
                        yield chunk[offset : offset + CHUNK_BYTES]

            yield bounded()
            completed = True
        if not completed:
            raise ValueError("resource context suppressed incomplete stream scope")
