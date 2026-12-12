# VER35l — Admitted native pilot outer observation diagnostic

**Work item:** [#21205](https://github.com/adhithyan15/coding-adventures/issues/21205).
**Parent:** VER35g, VER35i, #21189.

Add a separately named diagnostic, not a qualification backend. A trusted caller
supplies one native validator path and expected canonical SHA-256. Snapshot it
with the descriptor-hardened bounded reader, then passively admit the reviewed
x86_64 ELF profile and exact ordered dependency list `libgcc_s.so.1`, `libc.so.6`,
`ld-linux-x86-64.so.2`. Refuse unsupported inputs before Docker/host discovery.
Never execute the subject on the host or pass it to ldd, a loader, Cargo or a
candidate-supplied tool/configuration. Snapshot identity is not source provenance.

Reuse the fixed trusted observer tool bundle. Its host bytes/configuration and
runtime provenance/immutability are explicit application preconditions. Add only
the fixed trusted x86_64 libgcc runtime path if missing, with hardened snapshot
capture and bounded aggregate payload. Require the selected libc/interpreter
paths in that bundle. This fixed diagnostic runtime is not a newly authenticated
or recursively qualified production runtime provider.

Stage subject bytes at `/subject/codec-validator`, with no caller-controlled
image path, argv or rootfs metadata. Preserve root-owned 0555 payloads, 0755
directories, protected trace storage, read-only root/no network/private IPC,
uid65534 subject, no inherited capabilities/environment, resource bounds and
root-only independent observer export. Its only invocation is
`/subject/codec-validator --rcg-child <session nonce> enforce --rcg-container`.
The root strace launcher starts at exec, before subject startup/inner arming.
Candidate stdout/stderr cannot become root export or authoritative trace bytes.

Extract shared bounded image/container lifecycle and frame capture from the
fixed-tool selftest without adding candidate arguments to that public selftest.
Keep owned label/image-id checks, exact scoped container cleanup, aggregate
deadline and separate cleanup allowance. Capture raw frames first; only the
fixed-tool selftest applies its existing narrow fixture recognizers. Do not use
those regexes to grade arbitrary native traces. New native scope uses a fixed
`pilot` suffix, never arbitrary names. Confirm cleanup before returning data.

The diagnostic returns exact subject/runtime/image/argv identities and bounded
raw stdout/stderr/trace bytes for caller retention, explicitly unqualified.
CLI output encodes raw bytes canonically, emits fixed errors and exits nonzero
on unsupported prerequisites, failed export, subject nonzero status or cleanup
uncertainty. Zero only means successful bounded capture, never capability or
behavior qualification. Missing trace fails framing. Candidate markers/TAP are
data, never an independent verdict.

Strict trace parsing, complete descendant/terminal coverage, independent startup
baseline attribution, declared/static/observed comparison, installed artifact/
source/evidence/policy identities, runtime authentication and owner authorization
remain required. F13 stays unavailable. Tests use inert passive ELF fixtures and
fake trusted tool lifecycle operations; a real local run uses the known pilot
validator only. No exploit payload, real secret, registry/key/account operation.
