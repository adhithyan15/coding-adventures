# VER35bn — Bounded instrumented runtime frame data

#21292 continues VER35bm's separate instrumented build. Before adding runtime
execution or LLVM parsing, specify an independent host-free transport receiver
for ordinary native output plus a separately retained opaque raw profile.
Existing production compiler/native frame protocols and budgets stay unchanged.

New ver35_coverage_frame.decode_coverage_frame(payload) accepts exact immutable
bytes <=2MiB. Wire format is exactly six LF-terminated records with no extra
line/data/CR and one final LF:

    ver35-instrumented-native-frame-v1
    <status>
    <canonical base64 stdout>
    <canonical base64 stderr>
    <canonical base64 ordinary artifact>
    <canonical base64 raw profile>

Status is canonical unsigned decimal0..255, <=3digits, with no sign/whitespace/
leading zero. The three ordinary streams share the prior512KiB aggregate cap.
The separate raw profile must be nonempty and <=512KiB. Before each base64
decode, enforce encoded-length bounds for that stream's remaining budget;
then independently require strict base64, exact canonical re-encoding and
decoded length. This transport cannot enlarge any ordinary artifact/diagnostic
budget or accept an incomplete/missing profile. Frame/source/producer values
must not enter refusal text.

Return frozen status/stdout/stderr/artifact/profile bytes. ordinary() returns
exactly the original four-item tuple for the owning application to classify
with its existing fixed case contract; the pure receiver chooses no case or
command, invokes no host adapter and assigns no success meaning to status0.
describe emits only per-stream lengths/SHA256 identities, status and fixed
states: transport data-only; profile_format not-validated; source/tool/image/
instrumented_artifact bindings not-established; producer_origin
not-authenticated; coverage/semantic completeness not-established;
capability/eligibility not-evaluated. Opaque binary profiles are not parsed,
restored receipts or authenticated native evidence. A fabricated frame may
decode without having run a compiler.

Use inert binary/control/empty ordinary streams, all exit-status boundaries,
exact bytes/types/magic/framing, invalid/noncanonical base64/padding, encoded
allocation caps and decoded cumulative budget exhaustion, missing/over-budget
profiles, immutable results, no host acquisition and fixed error/privacy
controls. Meaningful coverage, full VER35/registry tests, Ruff/docs/lessons/
changelog and independent exact-head security review before push. No native
program, public assembler, runtime script or actual execution changes in this
slice; new isolated execution/profile collection needs a separate committed
spec and must use fixed source/ELF/tool/input roles plus verified cleanup.
Matching LLVM processing/measurement follows separately. F13 unavailable; no
executable evasion payload, package qualification, registry, hardware-key/
account/enrollment operation. Parent #21158/#21161/#21184/#21286.
