### Fixed — every file a package names is read from inside that package (#22496)

A package is a directory someone else wrote, and any file in it can be a
symbolic link. Before this change:

- `build()` read the user's manifest and every dependency's manifest with
  `parse_path`: no size limit, no regular-file check, and wherever a link
  led. A dependency manifest linked to a file holding a secret printed
  that file's first line in `BadDependencyManifest` (CWE-200, CWE-59,
  CWE-22). A FIFO as the user's manifest blocked `build()` for ever
  (CWE-835). Thousands of dependencies were read with no total limit
  (CWE-770).
- The resolve path read a manifest on the search path wherever its link
  led and *used* it: a package whose manifest linked to a manifest
  elsewhere resolved from the outside file (CWE-22).
- A `.mil` or `.mll` linked to nothing passed the containment check and
  was reported as missing; a file created where it pointed would later
  have been read (CWE-59).
- `BadDependencyManifest.error` was bounded only when printed, so a
  caller logging the field itself got a parse error quoting a 200,000-byte
  line (CWE-209).

Now:

- `read_contained` resolves a file's links and reads it only if it lands
  inside its package's canonical directory. A link out of the package
  (`Escaped`) is refused unread, and the error does not name where it
  pointed. A link to nothing is refused as "a link to nothing"; a file
  that is simply absent is still `ComponentSourceMissing`.
- `read_bounded` checks the file by path, opens it, and checks the open
  handle again: a regular file of at most the limit and, on Unix, the
  same device and inode (CWE-367). A file swapped for a device, a bigger
  file or another file between the check and the open is refused.
- `build()` reads every manifest through both, and charges them against
  one total. `build_with_read_limit(root, search, max)` sets it; `build`
  uses `ResolveBudget::DEFAULT.max_read_bytes` (16 MiB). Past it, the new
  `ResolveError::ReadLimitExceeded { package, max }`.
- The resolve path reads manifests and sources through `read_contained`,
  so a source is checked again at its read, not only beforehand by
  `component_paths`. A manifest on the search path that is a link to
  nothing is reported, not skipped.
- `BadDependencyManifest.error` is bounded to `MAX_ERROR_DETAIL_BYTES`
  when it is made.
- `required_capabilities.json` names what is read (`mosaic-package.toml`,
  `src/*.mil`, `src/*.mll` inside a package) and listed (search roots, one
  level deep) instead of `*`.

Not closed: a directory *above* a file swapped for a link between the
check and the open. That needs the reads behind an injected filesystem
interface opening relative to a held directory handle (CLAUDE.md rule
17), a recorded follow-up. Off Unix there is no stable file identity in
std, so only the opened file's type and size are rechecked.

`tests/contained_reads.rs` has 11 tests: each attack beside a control
that still works (an in-package link, a manifest at the limit, a regular
file, no manifest at all). Unit tests call `read_opened` with a file that
changed since its check and `read_component_source` with no earlier
check. Thirteen mutants, one per check, were each killed: containment
always true, dangling links not detected, the opened file's type, size or
identity unchecked, the total limit off by one or not charged, the stored
error unbounded, the scan or the user manifest skipping dangling links,
and each of the three reads uncontained.
