# VER35y — Unsupported Python and Ruby publisher quarantine

Work item #21229 under P0 #21183, following VER35x. Python/native-Python and
Ruby remain unqualified. Remove dormant candidate build/identity paths before
future gate work can accidentally expose them. This implements no transport,
package qualification, sender, registry setup or hardware operation.

Keep publish-python-pure, publish-python-native-build,
publish-python-native-upload and publish-ruby job identifiers, current needs
relationships and language/has_native selectors. Replace each unsupported body
with a named contents-read-only Ubuntu job and one unconditional constant
unavailable-profile error/exit1 step. Remove candidate checkouts, build tools,
build backends/gemspec/maturin/pip/gem actions, native build matrix, distribution
uploads/downloads, publishing environments, OIDC and secret references.
Native upload still depends on native build; a failed producer does not become
a publish opportunity. No manual override, continue-on-error or skipped refusal.

Preserve Rust's reviewed trusted-main preparation/refusal and npm's existing
body unchanged. Preserve parse/tag/gate/judge/attestation paths and the mandatory
F13 behavior. npm remains a separately unqualified transport; retaining its
code is not permission to publish or evidence of hardware artifact approval.
Other language platforms likewise require their own qualified profiles.

Update workflow/VER31 descriptions to show which lanes are quarantined rather
than advertising dormant OIDC/API-key build/upload paths as steady state.
Enabled transport/environment descriptions do not waive mandatory floors.
Do not delete/change accounts, keys or external registry registrations.

Standard-library controls extract actual literal job boundaries, requiring
unique known IDs, exact dependency/selector/read-only shapes, one allowed step
and exact unavailable-profile refusal. Unknown fields, environment/OIDC/secrets,
actions, matrices, source/build/upload steps or skip/continue behavior refuse.
Harmless text mutations exercise those controls. Execute each actual constant
script with inert forged-success marker data and require exit1. This is a
bounded workflow regression contract, not a general YAML/shell proof.
Run existing Rust quarantine, isolated-Python/no-expression and actual F13/
attestation refusal controls. Independent security review before push.

Future enablement is separate reviewed work: isolated candidate preparation,
exact wheel/sdist/gem artifacts, source/static/generated-interface/runtime/
Warrant/evidence/policy binding, artifact-bound hardware approval, credential-
isolated trusted senders and per-registry response/origin semantics. Each native
OS/architecture lane qualifies independently. Old workflow versions and external
account/ruleset trust remain outside this source patch. F13 unavailable; no
registry/account/key/enrollment or approval operation occurs here.
