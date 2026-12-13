# VER35f — Bounded pilot source objects

**Work item:** [#21192](https://github.com/adhithyan15/coding-adventures/issues/21192).
**Parent:** [VER35e](VER35e-data-only-codec-export.md), #21183.

## Data and authority

Admit exactly VER35e's selected source files from a trusted caller's expected
full lowercase SHA-1 Git commit. Authenticate each traversed commit/tree/blob
link by recomputing its Git object identity. Resolve fixed path components
from binary tree entries, not checkout paths or revision/path expressions.
Return a fresh byte mapping; never materialize a checkout or execute source.
The caller must keep that mapping immutable through export checking.

Expected revision authorization, trusted-main ancestry/freshness and obtaining
an authentic object database belong to the eventual workflow handoff. A
candidate supplying its own expected revision is not authorized source
admission. SHA-1 Git identity retains Git's collision-resistance assumption;
this is not a stronger signing primitive. Exact artifact identities use
SHA-256 independently. No F13 integration or release authorization is added.

## Object boundary

The pure traversal accepts a narrow `read_object(oid, limit)` collaborator.
It independently validates type, size and identity, including objects returned
by a buggy collaborator. Bound commits to 64 KiB, trees to 1 MiB, blobs to
8 MiB, all distinct objects to 64 MiB, distinct objects to 64, and entries in
one tree to 20,000. Parse complete trees once, require canonical Git ordering
(directory names compare with a trailing slash), reject malformed/duplicate
names and unknown modes, and require selected ancestors to be trees and selected
leaves to be regular non-executable blobs. Symlink/submodule selected paths
and missing files, including ASSURANCE.md, fail. Do not follow unrelated
entries or parents outside the selected closure.

The host adapter uses an explicitly trusted absolute Git executable and
trusted immutable Git metadata directory, never a candidate checkout's `.git`
instructions. Run only `cat-file --batch` from `/`, without filters, hooks,
replacement refs, lazy fetching, pager or network protocols. Clear inherited
environment, including credentials/config/alternate object variables; disable
system/global Git configuration. Local object database configuration must be
trusted, not candidate-controlled. External fetching is forbidden, and Git
versions lacking the explicit no-lazy-fetch option fail rather than fall back.

Bound response headers before interpreting lengths, validate response oid/type
and declared byte size before payload allocation, require exact framing, and
limit data operations in the adapter session to 30 seconds with deadline-aware
pipe reads and writes. Close pipes and reap the child on every exit, allowing
up to two seconds for EOF shutdown and two seconds after a forced kill. Do not expose stderr
or candidate paths/bytes in refusal messages. Unsupported POSIX process/pipe
controls fail. Candidate execution and network access are never fallback paths.

## Acceptance

Use harmless object fixtures to test malformed links/types/headers/tree paths,
duplicate names, selected symlink/submodule paths, identity mismatch, size,
object-count and cumulative budgets. Use a real local Git fixture to show
checkout drift/configuration files do not replace selected object bytes and
missing ASSURANCE blocks admission. Test adapter framing, deadlines, child
cleanup and its restricted command/environment without external services.
Run real pilot admission diagnostically; its missing ASSURANCE must fail.

This increment supplies source bytes and correspondence foundations, not the
workflow's independent authority isolation, capability/static/runtime/evidence
qualification or hardware artifact approval. All remain required before F13
can pass. No registry operation or account/key change is authorized here.
