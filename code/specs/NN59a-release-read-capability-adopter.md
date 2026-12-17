# NN59a: capability adopter for anonymous release reads

Owner: [#21360](https://github.com/adhithyan15/coding-adventures/issues/21360),
under [#21271](https://github.com/adhithyan15/coding-adventures/issues/21271).
This is the adopter specification only. No backend is qualified and live use
remains **Blocked**. It grants no authority and implements no runtime gate.
This block applies only to the optional application HTTP binding. Offline
producer/descriptor qualification and controller-operated GitHub operations
retain their own acceptance lanes and may advance independently; this adopter
adds no prerequisite to them, no new trainer and no twelfth release asset.
The existing training FS/stdout manifest, CLI, BUILD and nineteen-/four-result
Warrant suites remain unchanged. [NN59](NN59-scalar-affine-vm-experiment.md)
still owns the experiment and publication lifecycle.

## Accepted surface and consumer boundary

The pure protocol accepts only `get(relative_path, *, max_bytes,
timeout_seconds) -> (status, body_bytes)` and monotonic `now() -> seconds`.
Neither callback signature authenticates an implementation or confines Python.
A future program-owned generated consumer must link the selected implementations
explicitly; the library receives attenuated handles, exports no native backend
by default and cannot recover a wider parent handle through reflection, closure
cells, shared globals or serialization. Missing support fails before transport
construction, TLS initialization, DNS or a request. The current optional
hand-written [binding](../programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/release_read_http.py)
is unwired and is not an approved generated consumer.

The only origin is `https://api.github.com`, repository
`adhithyan15/coding-adventures`, and method GET. Reuse NN59's exact validated
tag, integer-ID and SHA grammars for these relative paths only:

- `releases/tags/<NN59-tag>` and `git/ref/tags/<NN59-tag>`;
- `git/tags/<40-lowercase-hex>` for at most four annotated-tag objects;
- `releases/<positive-ID>/assets?per_page=100&page=1` and page2.

Every path is beneath `/repos/adhithyan15/coding-adventures/`. No arbitrary URL,
response-supplied URL, other repository, payload download, write, settings,
redirect, cookie or credential facility is accepted. The consumer must enforce
targets at use, not merely accept a string checked earlier. Fixed headers are
GitHub JSON Accept, API version2022-11-28 and NN59's User-Agent; no caller header
map is exposed. A test backend is a separate denying/recording implementation,
never an identity substitute for a live backend.

## Qualified identity and effect closure

There is currently **no accepted live Python backend identity**. A future
qualification must pin this profile (`NN59-release-read-adopter-v1`) to exact
consumer source, manifest/interface bytes, Python-emitter source and artifact,
generated consumer bytes, backend source/artifact, Python ABI/platform/native
closure, independent effect-checker evidence and allowance/denial/confinement
evidence. These are references to existing VER evidence formats where supported,
not a new certificate framework. Self-reported names, booleans, hashes without
checked bytes, Rust/TypeScript exports or a renamed callback cannot establish
identity. Any changed or unavailable identity component requires requalification.

The dependency inventory must include at least these actual effect boundaries:

| Boundary | Required accounting before qualification |
| --- | --- |
| TLS trust | Exact CA/trust-store bytes/handles and native TLS build; certificate and hostname verification; no unexamined default-store or SSL environment fallback. |
| Resolver FS | Exact resolver/hosts/NSS inputs or a qualified broker; no implicit directory-wide read grant. |
| DNS | Query name `api.github.com` enforced by the qualified resolver/broker, including alternate resolver channels; resolver address alone is insufficient. |
| Connection/HTTP | Enforced IP/port plus hostname/SNI/HTTP Host and fixed method/path scope; CDN IP equality is not hostname confinement. |
| Environment/proxies | No token, cookie, netrc or ambient proxy discovery; synthetic denial controls for TLS/configuration environment paths, without reading an owner's credentials. |
| Entropy | TLS/native entropy and its actual provider/bounds, or explicit Unsupported; hashing and deterministic protocol tests do not account for TLS entropy. |
| Time | Explicit monotonic capability and native/socket timeout effects; vDSO or an injected function does not imply checked whole-closure effects. |
| Native closure | Exact urllib/ssl/socket/TLS/resolver/runtime dependencies and implicit callbacks/dispatch; Python AST import recognition is not whole-dependency effect proof. |
| Headers/memory | Header parsing, DNS/TLS/native allocation assumptions recorded separately from bounded body/JSON allocations. |

Preserve the existing16GET,65536-byte response-body,1048576-byte aggregate,
3-second supplied timeout and30-second observed dialogue limits. They do not
bound total transport memory or prove a hard DNS/stalled-read wall-clock limit.
Those stronger claims remain unsupported even if the bounded profile is later
qualified; no timeout or body-budget result may be relabelled as such a proof.
Two matching read fences are not atomic/CAS/ABA protection. Public-view404
cannot prove repository existence, permission or absence of hidden drafts.

## Named Unsupported outcomes

Required profile dependencies must refuse live construction when unavailable:
`UnsupportedPythonEmitter`, `UnsupportedBackendIdentity`,
`UnsupportedEffectClosure`, `UnsupportedTlsTrustClosure`,
`UnsupportedDnsBroker`, `UnsupportedEndpointConfinement` and
`UnsupportedNativeClosure`. Report the exact missing source/interface/backend
and its existing policy owner; do not replace it with a manifest net token.
`UnsupportedHardDeadline` and `UnsupportedTransportMemoryProof` separately
refuse those stronger claims; they are not hidden prerequisites invented for
the already narrower observed-time/body-budget contract.

[VER00 §§8.6–8.6.5](VER00-verified-shipping-program.md#86-generated-capability-modules-you-cannot-name-what-you-did-not-declare--ver23)
owns generated consumer modules, attenuation and checked effects (VER23/VER24).
Its network/DNS rules and [VER08b](VER08b-runtime-capability-conformance.md)
own the relevant broker/confinement obligations. Python analyzer connect/DNS
action normalization supplies no exact target proof. Current Rust/Go generator
support is not Python support. [#21007](https://github.com/adhithyan15/coding-adventures/issues/21007)
is related **TypeScript-only** work. No unverified VER GitHub issue number is
assigned here. The consumer blocker stays under #21360/#21271 until linked
upstream support actually discharges it.

## Future tests and observable acceptance (not executed here)

| Future control | Required observation without live network |
| --- | --- |
| Missing emitter/effect/broker or wrong backend/profile/source/ABI identity | Named Unsupported before any transport/TLS/DNS factory call; counters stay zero. |
| Overbroad or reflected/reconstructed parent handle | Attenuation/sealing refusal, no recovered host object or extra operation. |
| Wrong host/repository/path/method/port, response URL or header injection | Actual narrow consumer denies before its recording backend; no string-only fake success. |
| Proxy/credential/CA/resolver/entropy/time escape | Synthetic effects are denied or explicitly Unsupported; no owner environment/secret reads. |
| Generated-output or dependency/effect evidence drift | Fresh generation/checked closure mismatch refuses; cross-language or self-attested evidence does not pass. |
| Positive test implementation | The same interface contract runs against explicit in-memory/recording/denying backends, labelled test-only. |

Before future implementation, retain actual failing admission/denial regressions
and independent oracles; then qualify exact source and applicable unit/property/
fuzz/coverage boundaries. A generated Python backend, complete declared closure
and real allowance/denial/confinement evidence are required before a separately
authorized live-binding qualification. Mocked transport success is not that gate.
Source proof, SAT/typecheck, general CWE absence, actual HTTP service capability,
producer/source qualification, public-byte inference, publication and Forme
remain distinct and incomplete. This specification executes none of those lanes.
