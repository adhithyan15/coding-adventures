# Credential-free crate upload preparation

ver35_crate_upload.py prepares immutable request bytes for the closed
wasm-leb128 profile. It runs source/export admission as data, retaining the exact
compressed archive from the same opened stream, and never invokes Cargo or a
network/credential provider. No sender exists in this entry.

    python3 -I /trusted/main/code/scripts/ver35_crate_upload.py \
      --package code/packages/rust/wasm-leb128 --version VERSION \
      --source-revision COMMIT --artifact /candidate/codec.crate \
      --git-dir /trusted/source-objects.git
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_crate_upload.py

The official Cargo registry API describes a PUT to the fixed crates.io origin
and /api/v1/crates/new path: little-endian32bit metadata length, JSON metadata,
little-endian32bit crate length and the exact crate bytes. The preparer derives
only the admitted zero-dependency/empty-feature metadata, description, MIT
license, repository and exact README text. README is bounded64KiB and metadata
128KiB. Unknown source/export profiles and unsupported/oversized data refuse.
The documented frame does not establish server acceptance or authorize a test
upload. See VER35w's inspected official source reference.

The byte-bearing API returns frozen metadata/archive/body bytes. CLI output
contains only identities and fixed request context/nonsecret headers, with
publication_authority not-granted and eligibility not-evaluated. There is no
send, token, registry override or qualification flag. Tests decode both lengths
independently and compare the archive tail exactly, including after later input
path replacement. Local preparation of the existing pilot produced35,558archive
bytes,10,009metadata bytes and45,575framed bytes without any upload.

Future sender/workflow migration must remove candidate package-manager access
while credentials are available, independently verify full evidence/policy/
artifact-bound hardware approval and transfer these exact bytes. Credential
isolation, redirect/response semantics and old workflow trust remain open. The
Rust workflow is now quarantined by VER35x: preparation then unconditional
refusal, with no publishing identity or Cargo path. The qualified sender
remains tracked under #21183 and needs separate reviewed enablement.
This preparer grants no qualification, approval or publication authority; F13
stays unavailable. See #21227. No registry/account/key operation occurs here.
