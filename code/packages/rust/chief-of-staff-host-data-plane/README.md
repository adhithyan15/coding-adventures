# chief-of-staff-host-data-plane

`chief-of-staff-host-data-plane` is the manifest-blind authorization boundary
between an authenticated child request and injected channel/model services.
Every request reloads the exact durable pipeline binding, registration, immutable
channel claims, active topology, and directional membership. Receive and
acknowledge require a read binding, publish requires a write binding, and model
calls must exactly match the launch-time selector, temperature, and token cap.
Tool-aware turns may first discover definitions from the binding-aware injected
D18D authority, may offer only a catalog exactly equal to those definitions,
and returned calls execute only through that injected authority.

The dispatcher redacts all failures into the stable host-control taxonomy and
validates service responses before they re-enter the authenticated session.

`AuthorityBackedHostDataPlaneService` is the concrete execution layer. It opens
the real durable encrypted receiver/originator endpoints, retains a bounded
receive-to-ack delivery ledger, provisions sealed receiver grants before a
publication, and maps provider-neutral text and tool-aware completion calls to an
exact model client. Tool declarations and replayable prior results remain model
inputs here; model-emitted calls execute only through the separately injected
`ModelToolDispatcher`, which retains D18D catalog and invocation authority.
Keys are released one operation at a time by `ChannelKeyAuthority`; provider
credentials and selection remain behind `ModelProviderAuthority`. Neither secret
boundary is visible to the payload-blind dispatcher or orchestration core.
The complete offered catalog must equal the installed dispatcher catalog, not
merely be a permitted subset. `ModelToolDispatcher` keeps D18D catalog policy
and execution outside the model gateway while preserving exact calls and
structured results across turns.

A dispatcher may offer a host no tools at all. The protocol cannot encode an
empty catalog, so `ListModelTools` then fails with `Unavailable` and the host
completes without tools (D18V V-D2c).

`ExactModelProviderRegistry` supplies an immutable exact-selector implementation
for already-constructed clients. Provider and channel output is validated against
the public wire bounds before it can turn into an authenticated-session framing
failure.

The service serves no channel operation. Since D18S P2.6d-2c each agent's
channel keys live only in that agent's broker process, which answers its
receive, publish and acknowledge itself; the daemon holds no channel key. A
channel request that reaches this service is answered `Unauthorized`, and in
production none can: the supervisor refuses to launch a host bound to a
channel without a broker.

The production daemon injects this service only when it configures models
or smart-home tool grants. It provisions exact Ollama clients; absent
declarations retain the unavailable service. No secret format or default
network endpoint is invented here.

## Validation

```sh
cargo test -p chief-of-staff-host-data-plane -- --nocapture
cargo test -p chief-of-staff-host-control-protocol -- --nocapture
cargo clippy -p chief-of-staff-host-data-plane --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc -p chief-of-staff-host-data-plane --no-deps
```
