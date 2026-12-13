# Type-admitted release archive input

The release gate's existing archive inspector now borrows its BinaryIO view
from the shared qualified pinned-reader application adapter. Linux O_PATH pins
only the requested leaf after no-follow ancestor traversal; regular single-link
type admission precedes any readable open. Reading follows only the held
trusted current-process `/proc/self/fd` link and checks exact inode metadata.
Unsupported hosts/facilities/procfs refuse without a readable-path fallback.

The Python file view uses `closefd=False`. The pin lease owns and closes its
descriptor exactly once after use, including parser or file-view failure.
Explicit ExitStack cleanup preserves the archive parser's original consumer
exception mapping while still running final pin/stamp checks. The parser also
keeps its independent before/after checks, bounded gzip/tar/profile/member/path/
PAX limits and unchanged source/hash/optional compressed-byte results.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_artifact_pinned.py

Tests guard a harmless device metadata pin against any readable device open,
exercise FIFO/link/ancestor/unsupported/proc/same-byte-wrong-inode/replacement/
late-change and descriptor ownership/errors, and retain the original parser
controls. This is a Linux/procfs host boundary, separate from the archive's
unchanged lexical POSIX path rules. Other host platforms need qualified
operations. Host/procfs trust, immutable staging and unseen ABA limits remain;
no source/effect/origin/publication qualification or new authority follows.

Thin security delivery depends on the shared hardened reader in #21356.
The isolated Python entry loads only its resolved trusted sibling directory;
all three publishing gate stages extract the gate and shared reader from one
resolved main commit. Real copied-entry subprocess tests keep hostile CWD and
PYTHONPATH shadows excluded, refuse a missing reader, and execute the actual
paired staging commands against a separate inert Git fixture. Paths alone do
not authenticate the trusted stage or protect it against its owning host.
It must preserve main's existing inspector API without importing unrelated
warehouse compressed-capture changes. See
[VER35dg](../specs/VER35dg-pinned-release-artifact-input.md),
[artifact contract](../specs/VER35c-artifact-inspection.md) and #21371.
