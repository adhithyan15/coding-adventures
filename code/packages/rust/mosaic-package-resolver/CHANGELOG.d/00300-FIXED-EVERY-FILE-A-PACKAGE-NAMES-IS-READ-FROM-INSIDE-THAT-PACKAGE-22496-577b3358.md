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
  inside its package's canonical directory. A link out of the package and
  a link to nothing are one refusal, "resolves outside its package, or to
  nothing", which names neither the target nor whether it exists
  (CWE-200, CWE-203); a file that is simply absent is still
  `ComponentSourceMissing`. `LayoutResolveError::SymlinkEscape` loses its
  `canonical` field (the target) for the same reason, and `build()`'s
  dependency lookup no longer follows a manifest link (`is_file`), which
  had made a link to nothing read as `DependencyNotFound`.
- `read_bounded` checks the file with `lstat`, opens it with
  `O_NOFOLLOW | O_NONBLOCK | O_NOCTTY | O_CLOEXEC` on Unix, and checks the
  open handle again: a regular file of at most the limit and, on Unix, the
  same device and inode (CWE-367). A file swapped at any moment for a
  link, a FIFO, a device, a bigger file or another file is refused, and a
  swapped-in FIFO cannot block. `libc` is a new Unix-only dependency, for
  those four constants only.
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
std, so only the opened file's type and size are rechecked. The second
review found one existence probe left (LOW, CWE-203): `canonicalize`
resolves `..` on the real filesystem, so a link that leaves the package
and comes back through `/probe/dir/..` resolves only if `/probe/dir`
exists. It reveals whether a directory exists, not file contents. A hard
link to an outside file also passes. Both are recorded with the
directory-swap residual: they close with root-relative resolution.

The security review of the first version reproduced two races it left
open, both on the file itself rather than a directory above it: a file
swapped for a link between `canonicalize` and the open was read (24 of
53,395 resolutions returned the outside file's text), and a file swapped
for a FIFO blocked the open for ever. It also found the escape error
named the target, and that "outside" and "to nothing" read differently.
All are fixed as above; the reviewer's 40 s and 60 s races ran 47,807
and 28,097 resolutions on the fix with no leak and no block, and
`tests/read_races.rs` runs them for 4 s each.

`tests/contained_reads.rs` has 12 tests: each attack beside a control
that still works (an in-package link, a manifest at the limit, a regular
file, no manifest at all), and one that an escape and a link to nothing
print the same. Unit tests call `read_opened` with a file that changed
since its check, `read_bounded` and the open with a link and a FIFO, each
case of `resolve_inside`, and `read_component_source` with no earlier
check. Eighteen mutants, one per check, were each killed: containment
always true; dangling links taken for missing; an in-package directory
link judged an escape; the opened file's type, size or identity
unchecked; the pre-open check gone or following links; `O_NOFOLLOW` or
`O_NONBLOCK` dropped; the total limit off by one or not charged; the
stored error unbounded; the scan, the user manifest or the dependency
lookup following or skipping links; and each of the three reads
uncontained.
