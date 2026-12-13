# VER35cv — Retain a fixed source bundle through held Linux descriptors

#21348 follows VER35ct/#21347 and the pin-before-readable-open repair
VER35cu/#21349 under #21331/#21161/#21158. Add application-boundary
`ver35_producer_source_snapshot.snapshot_producer_sources(*, expected_sha256)`.
Only a separate expected manifest pin enters; no public directory/path/backend/
profile/command/report override or CLI. Fixed repository root beside this script:
ver35_definition_bundle. It may remain unavailable until native source authorship;
this feature alone does not provide a producer or successful build.

Exactly manifest.json, main.rs, statements.rs. Reuse unchanged pure bundle limits
and core: manifest4096bytes, main65536, statements16384, total81920. Validate pin
shape before filesystem access. Reuse shared qualified Linux no-follow directory,
O_PATH regular/exact-one-link leaf pin, trusted fixed /proc/self/fd readable open,
full stamps and bounded held-FD reader. Never repeat readable type probing.

Hold fixed root and all three leaf pins before reading. Check initial root stamp
and exact directory entries with bounded scandir iteration: reject duplicate/
unknown/fourth entries immediately, never materialize an unbounded listing or
follow DirEntry links. Reject physical dev/inode aliases independently of link
count. Retain every initial leaf stamp, read only corresponding pinned regular
FD through the shared proc helper, and retain bounded immutable bytes.

After reads, repeat bounded entries/root stamp, reopen each fixed leaf with
O_PATH/no-follow and require exact initial stamp, then reopen the fixed root
through the full no-follow walk and require its original stamp/identity. Existing
pin final-stamp and regular-reader pre/post checks remain active. Feed retained
manifest/member bytes and external pin into unchanged pure receiver. All pins,
read/proc/root/probe descriptors close on success and every refusal. No compiler,
source execution, source discovery or native parser is invoked.

Return a frozen snapshot containing the frozen pure bundle. Descriptions retain
its exact source-set/member identities and unknowns, plus physical_layout
observed-fixed-roles-matched, snapshot_atomicity not-established and explicit
trusted-host/procfs/immutable-staging assumptions. No private path/FD/raw source
in errors/descriptions. Observed replacement (even byte-identical inode swap),
layout/pin/byte drift refuses. Unseen ABA/host/procfs control and atomic multi-file
snapshot remain limitations, not waived checks or authenticated source origin.
Later builds must stage retained admitted bytes, never reopen source paths.

Tests: independent complete inert three-file positive root and original byte
retention after later replacement; exact roles/bounded enumeration; malformed pin
before opens; real ancestor/root/leaf symlink, hardlink/FIFO/directory/missing/
extra/overbudget/member/manifest refusals; duplicate physical identity under a
disabled link-count premise; before/after stamps/path/root/leaf identity drift
and byte-identical swaps. Use complete-positive fixtures and require the intended
refusal message so an earlier unrelated admission cannot pass a negative. Verify
all descriptors close on open/read/recheck/core/teardown errors, frozen data,
fixed privacy and API override refusal. High meaningful coverage/full VER35/
registry/Ruff/docs/lessons plus exact-head independent review before push.
Preserve every legacy reader/source/native/compiler/installed contract.

This is host source-data admission only. Actual native files, versioned build/
instrumented roles, fixed controls/installed capture/fresh native coverage and
source/type/place/operand/SDK/effect/origin/eligibility closure remain separate.
No package executes or release qualifies; F13 unavailable; no registry/key/
account operation.
