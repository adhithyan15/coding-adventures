"""Select CAS02 backends behind the ObjectBackend interface.

open_backend() is the only selection point: callers name a profile and get
an ObjectBackend. Platform probing and every messy construction detail live
here, so neither the VerifiedCAS facade nor any backend implementation
changes when a profile is added or a platform rule changes.

Profiles: "auto" (this host's file backend), "linux", "macos", "memory".
File profiles need an explicit existing root and max_object_bytes; memory
needs neither. Imports stay lazy so importing this module selects no host
provider, matching the package root's purity rule.
"""

from __future__ import annotations

import os
import sys

from .core import BackendError, ObjectBackend

_PROFILES = ("auto", "linux", "macos", "memory")


def open_backend(
    profile: str = "auto",
    *,
    root: str | os.PathLike[str] | None = None,
    max_object_bytes: int | None = None,
) -> ObjectBackend:
    """Return an ObjectBackend for a profile without touching backends."""
    if profile not in _PROFILES:
        raise ValueError(f"unknown backend profile: {profile!r}")
    if profile == "memory":
        from .memory import MemoryBackend

        return MemoryBackend()
    if profile == "auto":
        if sys.platform == "linux":
            profile = "linux"
        elif sys.platform == "darwin":
            profile = "macos"
        else:
            raise BackendError(f"no file backend profile for platform {sys.platform!r}")
    if root is None:
        raise ValueError(f"{profile} backend requires an explicit root")
    if max_object_bytes is None:
        raise ValueError(f"{profile} backend requires explicit max_object_bytes")
    if profile == "linux":
        from .filesystem import LinuxFileBackend

        return LinuxFileBackend(root, max_object_bytes=max_object_bytes)
    from .macos import MacFileBackend

    return MacFileBackend(root, max_object_bytes=max_object_bytes)
