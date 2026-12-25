# VER35ct — Fixed producer source bytes require an external manifest pin

#21347 is the pure first prerequisite for #21331 after VER35cs/#21346 measured
6542helper bytes against2903remaining legacy bytes. No actual build or trusted
source authority follows. Add pure `ver35_producer_sources.decode_source_bundle(
manifest, sources, *, expected_sha256)`; manifest bytes, exact dict of retained
bytes and separate expected lowercase SHA256 only. No paths/backend/CLI/profile/
source discovery or caller executable selection. Preserve all legacy contracts.

One canonical sorted compact ASCII JSON object plus LF, maximum4096bytes,
depth4 and128nodes. Root fixed strings: schema ver35-producer-source-bundle-v1,
profile typed-statements-v1, scope closed-producer-source-data, compiler_commit
0ef1bc386059596dada8fb65b50425aab2ea637a, edition2021, entry main.rs,
producer_origin not-authenticated, capability_verdict and eligibility not-evaluated.
Only additional fields members and total_length. Independently validate the
expected pin and exact canonical manifest SHA256; a digest match is data
correspondence, not a signer/source-trust/build/effect receipt.

Exactly two ordered member rows and two source dict keys: main.rs then
statements.rs. Each row exactly name,length,sha256; lowercase64hex digest,
positive integer length, no booleans. Main at most65536bytes, statements at
most16384bytes, aggregate total_length at most81920 and exactly the actual sum.
These limits cover measured62633+6542helper bytes and closed integration
headroom; they do not widen old single-source profiles. Bytes nonempty, strict
UTF8, no NUL; these are source-data constraints, not Rust syntax validation.
Match actual source bytes' hashes and lengths independently to manifest rows.
Refuse duplicate/extra/missing/reordered/traversal/aliased logical roles and
equal member byte identities; never normalize names or select a filesystem.
Physical hardlink/symlink/replacement admission belongs to later host adapter.

Frozen source members retain fixed role, exact bytes and independently computed
digest; frozen bundle retains canonical manifest and immutable ordered members.
Caller dict replacement after admission cannot replace retained bytes. Fresh
descriptions expose only fixed roles/byte identities/counts/budget profile and
external_pin matched-data-only. Source semantics/correspondence, physical-layout,
compiler-read completeness, build/producer origin, native/effect/eligibility
closure remain unestablished/unauthenticated/unevaluated. A matching invented
manifest cannot grant native execution or qualify a release.

Test independently authored complete manifest, exact member order/fields/roles,
strict lowercase external/member hashes and claimed/actual lengths, every
per-member/aggregate boundary including max-size valid data, mutable/nonbyte/
custom-provider/subclass/NUL/UTF8 rejection, alias/digest collisions, canonical/
duplicate/depth/node/wire bounds, input retention/model freezing, fixed private
errors and pure cold import under denied filesystem/process/network backends.
Unsupported API options refuse. High meaningful coverage/full VER35/registry/
Ruff/docs/lessons and exact-head independent read-only review before push.

Exact-read host admission must later bind fixed directory roles and reject
physical alias/symlink/special/replaced/mismatched members before tools. A
separately versioned production/instrumented build must stage all admitted
source bytes and explicit source-set identity, retain old64KiB profiles and
refuse missing/extra source members. Actual build/fixtures/source replacement
controls/cleanup and fresh native coverage remain separate prerequisites.
No Rust producer or package runs here; F13 unavailable; no registry/key/account
operation or release qualification.

## Standalone main delivery

This main-based slice delivers only the pure externally pinned source-bundle
receiver for #21347. Strict JSON is its sole local production dependency and
is already on main. Preserve the reviewed production implementation bytes and
all fixed bounds/refusal semantics. Current main added CI-S16 after the
warehouse implementation: migrate its cold-import/host-replacement test to
direct closed-input controls and update test descriptions before delivery.
Do not add parser/backend knobs or ratchet allowances. A byte-only API and
unit tests do not establish runtime denial of ambient services. See #21985.
Host snapshots, physical source layout, native compilation/coverage,
caller/source trust and qualification remain separate; matching
caller-supplied hashes grants no authority.
