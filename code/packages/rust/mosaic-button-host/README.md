# mosaic-button-host

Neutral provider contract and portable host-side Button session. `ButtonSource`
compiles the authored `.mil`, `.mll`, and optional `.msl` with the existing
compilers. A caller constructs and registers a versioned provider. The session
owns semantic state and accepts two narrow host ports: scoped `AgentAuthority`
and `DispatchSink`. It has no dependency on the in-memory provider or OS APIs.

Every mounted target is a generation-tagged semantic node wrapped in a
caller-unique `SessionId`. Agent ports bind a host-created authority object;
agent operations carry only target and operation. The host rechecks target,
liveness, disabled state, semantic risk and scope before asking the provider to
execute. Dispatch uses typed `Input` or `Agent` provenance and the model's
actual emit name.

The accessibility projection's action list describes roster capabilities; it
does not grant an agent permission. A disabled state or missing scoped grant
still refuses every invocation, and an agent-path provider error is returned
without provider detail because that detail may contain withheld text.

Styled and native-default source requests are passed to the provider. The
memory provider reports unavailable pixels as a degradation and never claims
native visuals.
