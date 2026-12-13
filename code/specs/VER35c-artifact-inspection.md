# VER35c — Bounded, unambiguous artifact inspection

**Parents:** [VER35](VER35-capability-safe-release-pilot.md) §5,
[VER31](VER31-tiered-release-standard.md) §7, and
[VER35b](VER35b-wasm-leb128-export.md).
**Work item:** [#21178](https://github.com/adhithyan15/coding-adventures/issues/21178).

## 1. One reader, one byte identity

Harden `release_gate.py`'s existing standard-library archive reader. Do not
introduce a second release authority. Inspection never extracts or executes.
Read one opened artifact, compute its compressed length/SHA-256 while reading,
and return members and identity together. The gate uses that identity instead
of reopening a possibly changed path with an unbounded `read_bytes` call.
Keep the `artifact_members` convenience wrapper for existing non-authorizing
callers; the gate itself uses the complete inspection result.

Require the qualified Linux descriptor-relative no-follow/O_PATH reader and
trusted host-provided current-process procfs. Pin a regular exact-one-link leaf
before any readable open, then read only its held inode through /proc/self/fd
with exact identity and final pin/stamp checks. The archive BinaryIO view borrows
the owned descriptor; it does not close it early or reopen a path. Unsupported
hosts/facilities/procfs, observed changes and read errors explicitly refuse;
other platforms need separately qualified operations, never a readable type
probe fallback. Immutable trusted staging and host/procfs/ABA limits remain
preconditions, not consequences of these checks. The parser's independent
before/after checks remain. Publication still rechecks exact approved bytes.
See [VER35dg](VER35dg-pinned-release-artifact-input.md) and #21371.

## 2. Archive profile

The gate supplies the expected root from trusted package metadata:
`<registry-name>-<version>` for Rust and `package` for npm. The convenience
wrapper defaults to the `.crate` filename stem or `package` for `.tgz`; other
formats are unsupported. All entries, including directories, must belong to
that single root. Root names are bounded plain ASCII components.

Member paths must be valid UTF-8 POSIX names, at most 1,024 bytes, with
components at most 255 bytes. Refuse absolute names, empty components,
`.`/`..`, backslashes, colons and control characters. Permit one trailing
slash only on a directory. Do not normalize an ambiguous name into a safe
one. Reject duplicate logical paths, file/directory conflicts and a file that
is an ancestor of another entry. Directory entries contain no payload. A root
directory entry is optional. This is a lexical POSIX profile; platform-specific
filesystem aliases still require qualification in the consuming platform lane.

Permit regular files and directories only; reject symlinks, hardlinks, sparse
files, devices, FIFOs, sockets and privilege mode bits. Permit standard PAX
path/size/time/owner metadata, subject to the same resulting path/size rules;
reject sparse, xattr and other unqualified extension attributes. GNU long-name
headers may produce a bounded canonical name but cannot bypass entry checks.
Header decoding must be strict UTF-8. Archive identity includes metadata too.
Recognize POSIX ustar and GNU ustar magic explicitly. Decode text fields as
UTF-8, but do not interpret GNU's numeric extra-time area as a POSIX path
prefix. Unknown header layouts require separate qualification.
Require explicit directory types rather than V7 regular-file directory aliases.
Parse PAX records completely with unique keys: allowed keys are `path`, `size`,
`mtime`, `atime`, `ctime`, `uid`, `gid`, `uname`, `gname`. Global PAX may set
time/owner fields only. Permit at most one local PAX or GNU long-name header
before an entry; reject conflicting/orphaned directives. GNU long names have
one final NUL and no embedded NUL. All payload-block padding is zero.

Require well-formed headers and the two zero-block tar end marker. After that,
only zero tar padding is allowed; reject hidden additional archives or trailing
nonzero data, including data already buffered by the streaming parser. Finish
reading the gzip stream so checksum/truncation errors cannot be hidden behind
an early tar EOF. Fail closed on malformed input without echoing member names
or parser-supplied text into logs.

## 3. Independent budgets

Apply bounds before unbounded enumeration, allocation or decompression:

| Quantity | Bound |
|---|---|
| Compressed artifact bytes | 64 MiB |
| Total expanded tar bytes, including headers/PAX/padding | 128 MiB |
| Headers, including directories and metadata extensions | 20,000 |
| One regular payload | 8 MiB |
| Total regular payload bytes retained | 64 MiB |
| One PAX header payload | 64 KiB |
| One GNU long-name payload | 1,025 bytes (path plus final NUL) |
| Path depth, including root | 32 components |
| Explicit/inferred path-index nodes | 40,000 |
| UTF-8 bytes of unique path-index keys | 16 MiB |
| Read operations at each compressed/expanded budget layer | 100,000 |

Stream compressed hashing and gzip/tar reads within those budgets. A bounded
read wrapper must cap a requested allocation before delegating to gzip, since
an untrusted extension header may request a large read before normal member
iteration exposes it. Do not collect all `TarInfo` entries with `getmembers`
before checking their count. Use bounded gzip reads and fixed-block
`TarInfo.frombuf` header parsing, rather than depending on the streaming tar
parser's permissive EOF or private extension-normalization behavior. Empty
archives are not release artifacts.
Budget inferred parent-directory metadata as well as payloads; many deep
paths must not amplify into an oversized ancestor index. Bound read operations
as well as bytes so gzip filename/comment fields or many empty gzip segments
cannot turn a modest byte budget into an excessive small-read loop.

The inspection result contains exact member bytes, compressed `sha256` and
`length`. `gate.json`'s existing artifact object keeps `file` and `sha256` and
adds the inspected `length`; no authorization or tier rule is weakened. Keep
license/report/ASSURANCE, normalized-manifest and review-scope checks intact.

## 4. Acceptance

Preserve realistic Rust/npm archive bytes. Add harmless fixture controls for
each path/root/type ambiguity, duplicate and ancestor conflict, count/member/
aggregate/compressed/expanded/header budgets, malformed headers, truncated
gzip/tar, missing end markers, buffered trailing payload, linked/special or
changing input files, unsupported safe opens, and one-read digest/length.
Exercise the unchanged release-gate dry-run/security/authorization regression
suite and lint. Update synthetic fixtures to use their actual trusted package
root rather than arbitrary filenames that relied on root stripping.

Parser consistency is not source correspondence, evidence authenticity or
release qualification. #21161/#21172 still supply those independent checks;
owner hardware approval remains a separate requirement.
