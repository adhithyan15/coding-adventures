# KILN06 — Offline admission of the Go 1.26.1 Linux/amd64 SDK

**Status.** Accepted specification for the first N2x admission check. Runtime and platform qualification require separate evidence.

## Admission contract

On Linux/amd64, an internal verifier takes an absolute path to an unpacked SDK root, such as the directory containing `bin/go`. It copies the candidate into fresh private staging, verifies the complete staged tree against the fixed reference below, and removes the staging. Success returns the reviewed SDK identity. Any admission, verification or cleanup failure returns a refusal and no accepted identity. The caller receives no SDK path or executable handle for subsequent use.

Normal admission operates offline on directory contents. The implementation embeds the accepted distribution pin, tree digest and counts. It neither accepts replacement expectations from the caller nor derives them from a candidate's `VERSION` file, manifest or `go` command. This slice excludes a public CLI, archive extraction, SDK installation or execution, host-tool fallback, caching and scheduling. KILN05's runner and executable budgets continue to govern N2 independently.

## Fixed reference

The Go project's release listing identifies `go1.26.1.linux-amd64.tar.gz` as the `archive` for `go1.26.1`, `linux`, `amd64`. The compressed artifact's digest and length were verified before inspection. Two independent computations over the verified archive agreed on the canonical tree digest, counts and payload size. [Official Go release metadata](https://go.dev/dl/?mode=json&include=all)

| Accepted field | Value |
|---|---|
| Compressed archive bytes | 66,791,587 |
| Archive SHA-256 | `031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a` |
| Canonical tree SHA-256 | `3cf1deb9ee564efbc372477b2d3302994e7f5af608bf1837045d4ee6e94c53fc` |
| Tree records, excluding the root | 16,657 |
| Descendant directories | 1,666 |
| Regular files | 14,991 |
| Owner-executable regular files | 54 |
| Total regular-file payload bytes | 232,162,996 |

### Canonical tree encoding

Use KILN02's `u64` and `str`. A `u64` is an unsigned 64-bit integer in big-endian order. A `str` starts with the `u64` length in bytes followed by exactly those UTF-8 bytes. A digest inside the encoding is 32 raw bytes. [KILN02 key encoding](KILN02-key-encoding.md)

Compute SHA-256 over the following concatenation in order.

```text
str("kiln-n2x-go-sdk-tree") || u64(1) ||
str("go1.26.1") || str("linux") || str("amd64") ||
archive_sha256 || u64(record_count) || sorted_records
```

The root is implicit. Include every descendant directory, including an empty one, and every regular file. Sort all records together by unsigned, bytewise ordering of their complete relative UTF-8 paths. Use slash separators, preserve case and spelling, and apply no Unicode normalization. Paths have no empty, `.` or `..` components. Do not include a leading or trailing slash.

| Entry | Record bytes |
|---|---|
| Directory | ASCII `D` followed by `str(path)` |
| Regular file | ASCII `F`, `str(path)`, one byte `0x01` if owner-executable or `0x00` otherwise, `u64(file_length)`, SHA-256 of the exact file content |

Ownership, timestamps and ordinary read/write umask differences are outside the logical encoding. Reject setuid, setgid or sticky modes and any file executable only for group or other. Source timestamps and inode identity still participate in change detection during copying.

### Audited origin of the reference

Reference preparation is a separate data procedure. Open the release artifact as a rooted regular file and take a bounded private copy. Verify the pin and length before parsing that same copy. Account for the complete gzip stream, tar headers, padding and terminator without creating paths from archive names. Resolve effective member names before validation. Require one `go/` root, explicit directory parents, unique effective names and ordinary directories or regular files. Reject escaping paths, links, special or sparse entries, unsupported extensions and trailing data. Strip the one `go/` prefix and each directory record's trailing slash when deriving the relative tree.

The single gzip member expanded to 244,422,656 tar bytes, ending with two 512-byte zero blocks. The 16,660 physical headers covered 14,991 regular files, 1,667 directories including the root, and two local PAX headers. There were no duplicate effective names, missing parents or empty directories. File modes were 0644 or 0755, and directories were 0755.

Each PAX header supplied one UTF-8 `path` override. The effective files are `test/fixedbugs/issue27836.dir/Þfoo.go` and `test/fixedbugs/issue27836.dir/Þmain.go`. The PAX payloads were 50 and 51 bytes. In each case the extension header, padded payload and file header occupied 1,536 bytes. The reference hashes the two effective file paths and their payloads. The PAX metadata contributes no additional tree record. Normal admission contains no archive parser.

## Candidate traversal and staging

1. Refuse unsupported hosts before traversing the candidate. Open the absolute candidate root through held, no-follow directory descriptors. Every descendant lookup must stay beneath the held root. Reject symlinks, magic links and subordinate mount crossings, including same-device bind mounts. Rooted `openat2` with `RESOLVE_BENEATH|RESOLVE_NO_SYMLINKS|RESOLVE_NO_MAGICLINKS|RESOLVE_NO_XDEV` is one way to enforce the descendant boundary. Refuse if the implementation cannot enforce it.
2. Enumerate directory entries in bounded batches. Inspect the held type of a leaf before a data-bearing open. Reject devices, sockets, FIFOs, other special leaves and regular files with link count other than one. One Linux implementation can inspect an `O_PATH|O_NOFOLLOW` descriptor, then reopen that exact held regular inode through trusted procfs with nonblocking and close-on-exec flags. Compare descriptor identities before reading. Do not reopen the unchecked candidate pathname.
3. Apply KILN05's private staging trust checks before any `mkdir`. Establish canonical absolute paths for the candidate and the intended private base, and verify that neither is equal to or beneath the other. Reject a destination at or beneath `/tmp`, `/var/tmp` or `/run`. Walk from the filesystem root through held, no-follow directory descriptors. Every existing destination ancestor, including the root, must be owned by UID 0 or the verifier's effective UID and must deny group and other writes. Create any missing private components only relative to a verified parent. Require the private base leaf and the new staging directory to be owned by the effective UID with mode 0700 during population. If canonicality, disjointness, ownership, permissions or identity cannot be established, refuse.

   Hold distinct source and destination root and parent descriptors. Verify that each name still identifies its held directory before using it. Stream bytes into exclusively created files at verified destination-relative names. Enforce bounds while reading. Compare source device, inode, type, link count, size, executable class, mtime and ctime across the read. Recheck enumerated entries and directory identities for disappearance or replacement. On cleanup, compare each name to its recorded identity through its verified parent before changing permissions or deleting anything. Refuse on a mismatch and preserve any swapped or unrecognized entry and its contents.
4. Create fresh inodes with verifier ownership. Copy content and the admitted executable class only. Do not carry across source ACLs, xattrs, capabilities, links or ownership. After population, seal data files to 0400, executables to 0500 and directories to 0500. Close writable handles. Independently walk the actual private tree, verify its effective modes and recompute the digest, counts and payload total from staged bytes. Require a match on every accepted field applicable to the tree.
5. On success or failure, release handles and remove only verified staging owned by this invocation. Restore owner write permission on held directories as needed for removal. A source change after copying and source checks finish cannot affect the staged bytes. The identity applies to the verified copy at verification time. Owner-private permissions assume other processes with the verifier's own authority are trusted.

## Resource limits

One MiB is 1,048,576 bytes. Check counts and remaining budgets before allocation and while streaming. File metadata cannot enlarge a read or copy budget. Each candidate-copy or staged-verification pass may read at most one admitted tree's regular-file payload. The compressed and expanded-stream limits apply only to reference preparation.

| Quantity | Ceiling | Observed reference |
|---|---:|---:|
| Compressed input | 96 MiB | 66,791,587 bytes |
| Expanded tar, including all headers and padding | 768 MiB | 244,422,656 bytes |
| Regular-file payload per tree pass | 512 MiB | 232,162,996 bytes |
| Individual regular file | 128 MiB | 25,774,723 bytes for `pkg/tool/linux_amd64/compile` |
| Descendant tree records | 32,768 | 16,657 |
| Components per relative path | 32 | 14, including the final name |
| Relative directory depth | 32 | 13 |
| Relative path length in UTF-8 bytes | 1,024 | 105 |
| Component length in UTF-8 bytes | 255 | 80 |

## Acceptance and relationship to execution

The positive case must verify the fixed identity of a candidate corresponding to the reviewed release. Refusal cases cover a missing or modified compiler, altered standard-library source, an extra regular file or empty directory, executable-class change, wrong distribution or host, a limit violation, link or mount escape, a FIFO without a writer, a controlled replacement during copying, and mutation of staged bytes before verification. A FIFO must refuse without waiting for a writer. Reference-preparation checks cover duplicate or escaping effective archive paths. Expected values must come from the reviewed reference.

This check establishes SDK contents. Confined use on Linux additionally requires positive N2 lifecycle evidence and the actual staged static CLI build-and-test fixture. A subsequent N2x execution fixture must establish the Go driver's subprocess, standard-library, coverage/vet, test-executable and disposable work/cache requirements under isolation. Native macOS and Windows SDK, loader/runtime and isolation proofs remain prerequisites to N3 migrating a real package. Bitset's existing build files remain authoritative. [KILN05 native bootstrap](KILN05-native-bootstrap.md) · [Kiln backlog](KILN-BACKLOG.md)
