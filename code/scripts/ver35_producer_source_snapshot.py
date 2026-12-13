"""Fixed source-data admission retains bytes, never paths for a later build.

Only the application-selected repository root is read. All Linux O_PATH/type/
procfs/descriptor bounds reuse the shared reader; the independent pure bundle
receiver binds retained bytes to the separate pin. Observed physical agreement
is finite host-trusted data, not source semantics or an atomic receipt. VER35cv.
"""

from __future__ import annotations

import os
from contextlib import ExitStack
from dataclasses import dataclass
from pathlib import Path

import ver35_candidate as reader
import ver35_producer_sources as pure

ROOT = Path(__file__).with_name("ver35_definition_bundle")
FILES = (("manifest.json", pure.MAX_BYTES), *pure.ROLES)
NAMES = frozenset(name for name, _ in FILES)


class SourceSnapshotError(Exception):
    """Fixed refusal without private paths, source text, OS errors or FDs."""


@dataclass(frozen=True)
class SourceSnapshot:
    bundle: pure.SourceBundle

    def describe(self):
        return self.bundle.describe() | {"schema": "ver35-producer-source-snapshot-diagnostic-v1",
                                         "physical_layout": "observed-fixed-roles-matched", "snapshot_atomicity": "not-established",
                                         "host_assumption": "trusted-immutable-staging", "procfs_assumption": "trusted-current-process"}


def _names(directory):
    names = set()
    # Stop on a duplicate/unknown/fourth entry instead of allocating listdir's
    # entire attacker-expanded directory. DirEntry type/link methods never run.
    with os.scandir(directory) as entries:
        for entry in entries:
            if entry.name not in NAMES or entry.name in names:
                raise SourceSnapshotError("producer source directory entries differ")
            names.add(entry.name)
    if names != NAMES:
        raise SourceSnapshotError("producer source directory entries differ")


def snapshot_producer_sources(*, expected_sha256):
    try:
        pure._sha(expected_sha256)
        with ExitStack() as stack:
            root = stack.enter_context(reader._open_directory(ROOT))
            root_stamp = reader._stamp(os.fstat(root))
            _names(root)
            pins, physical = {}, set()
            for name, _ in FILES:
                pin, stamp = stack.enter_context(reader._pin_regular(root, name))
                if stamp[:2] in physical:
                    raise SourceSnapshotError("producer source physical member identities collide")
                physical.add(stamp[:2])
                pins[name] = pin, stamp
            proc = stack.enter_context(reader._open_proc_fds())
            payloads = {}
            for name, limit in FILES:
                pin, stamp = pins[name]
                with reader._read_pinned(proc, pin, stamp) as descriptor:
                    _, payloads[name] = reader._read_descriptor(descriptor, limit, collect=True)
            _names(root)
            if reader._stamp(os.fstat(root)) != root_stamp:
                raise SourceSnapshotError("producer source held root changed")
            for name, _ in FILES:
                with reader._pin_regular(root, name) as (_, stamp):
                    if stamp != pins[name][1]:
                        raise SourceSnapshotError("producer source reopened member differs")
            with reader._open_directory(ROOT) as reopened:
                if reader._stamp(os.fstat(reopened)) != root_stamp:
                    raise SourceSnapshotError("producer source reopened root differs")
            bundle = pure.decode_source_bundle(payloads["manifest.json"], {name: payloads[name] for name, _ in pure.ROLES},
                                               expected_sha256=expected_sha256)
            return SourceSnapshot(bundle)
    except (pure.SourceBundleError, reader.CandidateError, OSError, ValueError, TypeError):
        raise SourceSnapshotError("producer source snapshot admission refused") from None
