# Medical evidence storage and CI repair v1

The active medical applications must satisfy the unchanged capability manifest
schema: use a language and one flat package name. This metadata correction grants
no new effects. Historical snapshots contain the old invalid labels; they are
historical evidence, not validated active packages.

Preserve the complete runtime trees from source-million-v1,
full-million-curriculum-v1, layout-repair-v2 and showcase-v2 as deterministic ZIP
assets. Preserve every original member's bytes and logical path, all existing
inventories, weights, native binaries and standalone download archives. A new
storage index binds archive digests, member digests/lengths and original inventory
(or ARTIFACTS catalog) digests. No schema relaxation, scan exclusion or invalid
ledger additions are allowed. Current code and frozen historical code are distinct
epochs; exact historical continuation requires materializing the captured code.

A standard-library application verifies all indexed payloads before restoring any
runtime. Its supported roots are a closed list of those four evidence sets. It
validates historical inventories against a logical view spanning loose payloads
and archived runtime members, without claiming that an old inventory describes
the new physical layout. Missing, unexpected, duplicate, unsafe path, symlink,
corrupt and oversized archive members fail closed. JSON duplicate keys fail.
Inputs have fixed byte/count bounds. Restoration targets a fresh private directory
with exclusive private regular files. It never imports or executes captured code.
Filesystem services are injected into the validation core; CLI assembly owns the
existing explicit filesystem capability boundary. Generated interfaces and OS
confinement remain declared gaps. Successful restoration is not clinical or
capability approval of the captured program.

Tests cover exact reconstruction, all logical inventory payloads, malformed and
corrupt inputs, path and archive limits, and refusal to overwrite destinations.
The unchanged repository-wide taxonomy suite must pass. CI adds only stdlib tests
and archive verification; numerical qualification stays local.

Separately, Venture web acceptance must resolve a patched parse5 while preserving
its existing jsdom API. First validate a pinned parse5 8.1.1 override with the
existing interaction tests on supported Node versions and npm audit. If the
existing CommonJS jsdom requires Node's require(ESM) support, raise the template's
Node floor accordingly. Do not skip audit, ignore the advisory or reproduce its
exploit. No numerical dependencies or new dependency names enter medical CI.

Before pushing, obtain an exact-head security review. Monitor all required checks
and merge only through normal repository protections after the repaired head is
green. Preserve the paper's original measurements and limitations.
