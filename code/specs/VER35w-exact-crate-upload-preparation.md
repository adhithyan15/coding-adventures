# VER35w — Credential-free exact crate upload preparation

Work item #21227 under P0 #21183. This slice prepares immutable request bytes;
it has no network/credential operation, publication authority or passing gate.
Future sender/workflow isolation and artifact/evidence/policy-bound hardware
approval remain mandatory. F13 stays unavailable.

Protocol reference: Cargo's official registry web API, Publish section,
https://doc.rust-lang.org/cargo/reference/registry-web-api.html . Authoritative
source doc/book/src/reference/registry-web-api.md in rust-lang/cargo, inspected
blob b9100d55ca9393842df264a70de21089e232f6c7. A PUT to fixed
https://crates.io/api/v1/crates/new uses application/octet-stream, Accept
application/json, and little-endian32bit metadata length, JSON metadata bytes,
little-endian32bit archive length, then the exact .crate bytes. Authorization is
required by the actual registry but absent from this preparer. Documented wire
framing does not establish real server acceptance or authorize a trial upload.

Extend the existing bounded archive inspector with a type-exact boolean
capture_compressed option defaulting false. When explicitly true, retain the
actual compressed chunks at the already bounded hashing reader, join immutable
bytes only after complete parse and descriptor stability checks, and return
them in an optional compressed field. Never re-open the input. Preserve every
existing gzip/tar/path/read/byte/type/alias check and default memory behavior.
Bound captured payload by the same compressed limit; do not capture expanded
stream chunks or append empty-read metadata. Invalid capture selectors refuse
before filesystem access. This is byte retention, not an inspection waiver.

The trusted entry supports only code/packages/rust/wasm-leb128. Reuse selected
raw Git source admission and closed source/export correspondence before framing.
Expected version/revision come from the caller; no candidate configuration,
Cargo command, hook or executable is consulted. Obtain members/identity/exact
compressed bytes from one inspected snapshot with capture enabled. All later
operations use those immutable bytes, even if original paths subsequently change.

Derive metadata only from the admitted closed profile: name wasm-leb128, vers
expected version, deps empty, features empty, authors empty, original validated
description, license MIT, fixed monorepo repository, exact artifact README text
and readme_file README.md. Documentation/homepage/license_file/links/rust_version
are null; keywords/categories empty and badges empty. The admitted original and
normalized Cargo documents already reject unknown/dependency/target/hook fields.
README must be strict UTF-8 and at most64KiB; metadata canonical compact sorted
UTF-8 JSON at most128KiB. Unknown or oversized data refuses, never truncates or
falls back to Cargo. Do not assert source/evidence truth beyond correspondence.

Frame unsigned32bit lengths explicitly, requiring actual bounded byte lengths
to fit before packing. Body ceiling is compressed archive limit plus128KiB+8.
Return frozen metadata/archive/body bytes and independently computed identities
for all three, expected source/version, fixed origin/method/path and nonsecret
Content-Type/Accept/Content-Length headers. The archive tail must be exactly
the inspected compressed bytes. No registry override, token, send/pass/waiver
option or ambient registry configuration is accepted. CLI emits metadata only;
trusted in-process consumers retain the immutable prepared body.

Tests independently decode the body, parse metadata and compare the exact crate
tail and identities. Cover source/export/context drift before framing, capture
selector/types/budgets/path replacement, README/metadata UTF-8/bounds, immutable
snapshots, unsupported profiles, header/endpoint closure and fixed diagnostics.
The pure framer performs no host service operation. Use the existing real pilot
archive for separate local preparation, never upload it. Independent security
review before push. Keep sender authorization/credential isolation, redirect and
response qualification, complete static/generated-interface/evidence closure,
Warrant and hardware approval open. No registry/account/key operation.
