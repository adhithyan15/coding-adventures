# VER35dg — Release archive type admission precedes any readable leaf open

#21371 under #21349/#21161/#21158; thin delivery requires #21356 on main first.
Existing release_gate._artifact_file opens O_RDONLY|NONBLOCK before fstat;
nonblocking does not prevent invoking a device open handler. Fix the host
boundary without a second parser/authority, generic filesystem provider,
legacy unsafe-helper fallback or any registry/key/account/F13 action.

Reuse qualified ver35_candidate._open_regular, requiring its reviewed Linux
O_PATH/no-follow/single-link/current-process /proc/self/fd/held-inode contract.
The gate's application adapter explicitly imports this existing host seam;
no reusable library acquires a new ambient/default backend. Preserve all
parser/gate signatures, archive format/member/path/ancestor/PAX/gzip/expanded/
compressed/read/count/hash budgets and states, optional retained original
compressed bytes, upstream linear tag/version regex and F13/authorization
semantics. Native/source/tool/capture profiles stay unchanged.

Replace only _artifact_file's duplicated path opener. Through the shared pin
reader, unsupported platform/facilities/procfs, symlink/special/directory/
hardlink/parent traversal/identity mismatches refuse before yielding an input.
Pin a regular exact-one-link leaf before any readable open; follow only the
held trusted current-process kernel FD link, compare full identity before use,
retain pin/read/proc/parent ownership and final pin check. No check-then-open,
numeric-PID or ordinary-path fallback. Real host-provided current-process procfs,
immutable trusted staging and unseen ABA/host trust limits remain explicit.
Update VER35c's previous POSIX qualification to this actual Linux/procfs
boundary. The lexical archive member-name POSIX profile remains unchanged;
other host platforms require separately qualified operations, not a fallback.

Construct the existing BinaryIO view with explicit closefd=False (or equivalently
proved bounded duplicate ownership) over the owned regular read descriptor.
Prefer borrowing: wrapper closes its Python view, shared context closes the FD
exactly once after use. FileIO construction/error/early close/parser failure/
context teardown must not leak, prematurely close/reuse or double-close the
owned descriptor. No path reopen or descriptor escapes inspect_artifact's
scope. Keep the parser's own before/after metadata checks as an independent
layer. Convert CandidateError at the application boundary to fixed GateError
ARTIFACT text without echoing underlying source/path/device/provider values.
Existing parser GateError data and non-I/O refusal semantics remain unchanged.

Tests use the complete shared pinned-opener fixture/support membership. A
harmless /dev/null metadata O_PATH pin is permitted only behind a wrapper that
fails BEFORE any readable special-file open; never invoke a device reader.
Include FIFO/directory/symlink/hardlink/ancestor/traversal, unsupported platform/
O_PATH/proc/facility, same-byte wrong regular proc inode, replacement after pin,
late metadata change, FileIO closefd borrowing/single close/fdopen error and
malformed archive teardown. Prove valid regular default inspection/member
wrapper remains identical; thin tests need only the common public default API.
Retain compressed-byte compatibility in a separate actual original-archive
check, without importing unrelated compressed-capture feature changes into a
main-based security PR. Existing archive parser/gate/F13/candidate/source/export
suites and meaningful coverage remain required. No actual secret/device payload.

Before implementation retain exact reviewed old gate source. Compare actual
original17-member0.2.0archive default+compressed inspection: exact SHA/length/
members/retained compressed bytes unchanged. Check unchanged parser/capture/
regex/gate ASTs and complete original artifact controls, qualifying only the
stronger host/refusal boundary. Full VER35/gate/archive/F13/registry/Ruff/full
Docs/lessons/diffcheck and independent exact-head review before warehouse push.
Prioritize dependency-ordered thin security delivery once #21356 merges and an
owned full checkout frees. No new package/native qualification or weaker guard.

## Consumer exception handoff

The shared directory context intentionally converts OSError/ValueError from
its read consumer to CandidateError. The archive parser already owns the
mapping of its gzip/tar consumer errors. Preserve that mapping: hold its pin
lease in an ExitStack and close that stack explicitly in finally, without
forwarding the parser's exception into the shared reader. All final pin/stamp
checks and descriptor cleanup still run before the original exception reaches
inspect_artifact. A pin/cleanup failure still refuses and may override a
consumer failure. Test original consumer exception identity through the private
adapter and unchanged public malformed-gzip refusal; no generic exception
shield, parser rewrite or unsafe fallback is needed.

## Isolated trusted-main command topology

Independent review found a fail-closed compatibility gap after8840ad3466:
release_gate.py is invoked with python3-I and publishing previously extracted
only this file from main. A normal top-level sibling import cannot resolve in
that topology. Correct this before pushing/delivery; it is part of the same
archive-reader integration, not permission to relax isolated execution.

Follow the established ver35_export_judge application entry: bootstrap only
Path(__file__).resolve().parent before importing the shared candidate reader.
The executing script and its sibling directory must be trusted; never use CWD,
PYTHONPATH, candidate paths or a caller-selected dependency override. All
standard-library imports stay before that bootstrap. Every existing python3-I
workflow invocation remains isolated. At each of the three gate extraction
sites, resolve refs/remotes/origin/main to one commit, then extract both
release_gate.py and ver35_candidate.py using that same revision into the same
trusted RUNNER_TEMP sibling directory. Extraction failures must stop the step;
no helper from the tag or an older main snapshot is accepted. Existing stage
ownership/tampering assumptions are unchanged, not authenticated by these paths.
No publish trigger, permission, token, environment approval or F13 logic change.

Test real isolated copied-two-file execution with --help and bounded original
archive inspection while hostile CWD/PYTHONPATH provide shadow gate/candidate/
stdlib/sitecustomize modules. Require the original copied shared reader, exact
archive member/hash/length result, and refusal if it is absent. Verify all three
literal workflow job boundaries, same-revision paired git-show commands,
fail-fast shell and unchanged isolated command lines. Positive and omitted
helper/tag-source/mixed-revision/nonisolated/failure-masking mutation controls
must actually fail assertions. Keep existing workflow hygiene/export judge tests
and original default/compressed archive compatibility. Rerun exact-head review.

## Standalone main delivery

Prerequisite #21356 actually merged at bef9564c5f65bd636a6dcd3e7b84137f12e96457
after exact-head CI/Books success and two merge reads. This main-based delivery
closes #21371 only after its own required checks/actual merge. Preserve main's
existing inspector API: apply only the retained reviewed opener/import/bootstrap
and three same-main-revision staging edits, with original bounded tests/docs.
Do not import warehouse compressed-capture, producer, native, source or runtime
changes. The shared candidate reader and its complete pinned fixture are already
byte-identical to the reviewed warehouse dependency.

Validate main parser/gates ASTs unchanged outside imports/opener/bootstrap,
actual original seventeen-member archive default result exact and eight complete
fixture outcomes/messages exact. Prior warehouse retained-compressed comparison
remains evidence for that separately warehoused API, not an added main feature.
Run original gate/archive/F13 and all main VER35 tests, focused adapter/isolated
entry and workflow controls, registry/Ruff/full Docs/lessons/diff checks, then
independent exact-head read-only security review before normal push/attached PR
and protected squash auto-merge. No publish/key/account/F13 qualification action.
