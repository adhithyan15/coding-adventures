# Closed producer source bytes need a separate manifest pin

`ver35_producer_sources.decode_source_bundle(manifest, sources, *, expected_sha256)`
is a pure data receiver. It accepts bounded canonical manifest bytes and an
exact dict containing immutable `main.rs` and `statements.rs` bytes. The separate
expected digest must match the complete canonical manifest, whose ordered rows
independently bind each actual member's length and SHA256.

The separately versioned `typed-statements-v1` profile fixes compiler/edition/
entry/roles and all unevaluated states. Main is capped at64KiB, statements at
16KiB, aggregate80KiB; manifest4KiB/depth4/128nodes. These bounds accommodate
the measured62633-byte legacy producer plus6542-byte helpers and integration
headroom without changing any old single-file profile. Sources are nonempty
strict UTF8 without NUL. This does not validate Rust syntax or discover imports.

Exact fields/order/roles/hashes/lengths, distinct member byte identities and
canonical compact ASCII JSON plus LF are required. Missing/extra/traversal/
alias roles, mutable/nonbyte/subclass/provider shapes and untrusted key callbacks
refuse. Frozen records retain original immutable bytes after caller mappings
change. Descriptions expose fixed roles and identities only, never source text.

A caller can invent code and compute its matching hash. Acceptance remains
`matched-data-only`: source semantics/correspondence, physical layout, compiler
read completeness, build receipt, effects, origin and eligibility stay unknown,
unauthenticated or unevaluated. No path, backend, compiler or execution authority
exists in this core. Physical symlink/hardlink/TOCTOU admission belongs to a
later exact-read host adapter, followed by separately scoped isolated builds,
actual controls/cleanup and fresh native coverage. All legacy surfaces remain.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_producer_sources.py

Tests cover an independent complete literal manifest, external pin and member
binding drift, real maximum role/aggregate sizes, malformed/aliased roles,
strict canonical/size/depth/node guards, invalid UTF8/NUL, immutable retention
and model freezing, custom provider/key callback refusal, closed host/authority
argument refusal and fresh diagnostic isolation. The main delivery replaces
historical runtime replacement controls to comply with CI-S16/#21985. These
unit tests do not demonstrate runtime denial of ambient services; confinement
and independent observation remain separate obligations. No Rust producer or
package runs. See
[VER35ct](../specs/VER35ct-producer-source-bundle-data.md), #21347/#21331/#21346
and #21161/#21184. No release qualification, registry/key/account operation
or F13 availability follows.
