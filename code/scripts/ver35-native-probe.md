# Native pilot outer capture diagnostic

`ver35_native_probe.py` snapshots an expected native validator, passively
checks the closed x86_64 glibc interpreter/dependency profile, then stages that
immutable snapshot at a fixed subject path. The host never executes it or
passes it to ldd/a loader. The separate root observer traces the nonroot
subject from exec, including loader startup before the inner sandbox is armed.
Existing fixed-tool selftests retain their candidate-free public interface.

The caller supplies the expected binary SHA-256 from trusted context. Trusted
host tool/runtime provenance and immutable configuration are preconditions;
recording their hashes does not establish them. The fixed trusted tool closure
and fixed libgcc path form this diagnostic runtime. This is not an authenticated
production runtime provider or a source/installed-artifact binding proof.

```bash
python3 -I /trusted/main/code/scripts/ver35_native_probe.py \
  --subject /trusted/download/validator --expected-sha256 EXPECTED_SHA256
python3 -m unittest discover -s code/scripts/tests -p test_ver35_native_probe.py
```

The only subject invocation is `/subject/codec-validator --rcg-child NONCE
enforce --rcg-container`. Read-only root/no network, proxy unsets, bounded
memory/pids/CPU/output/deadlines, separate identities/root trace storage and
verified scoped cleanup reuse the outer observer boundary. No caller-supplied
command, image path, native runtime search path or host mount is accepted.

Success returns exact native/runtime/image/argv identities and canonical base64
stdout/stderr/trace with SHA-256/length. Retain these raw bytes for independent
analysis. CLI exit zero means bounded capture completed with subject exit zero
and confirmed resource cleanup; it does not grade TAP, a candidate ARMED marker,
or native trace behavior. Status is always diagnostic, eligibility not evaluated.
Unsupported identity/profile/runtime, failed export/status or unknown teardown
fails with nonzero exit and fixed text.

The raw trace needs strict generic parsing, complete process-tree/terminal
coverage, approved startup/runtime attribution and declared/static/observed
comparison. Runtime authentication, static trait/callback/closure analysis,
installed source/artifact/evidence/policy binding and owner hardware approval
remain blockers. F13 stays unavailable. Tests use inert ELF metadata/fake tools;
a live run uses only the known codec validator, never an exploit or real secret.
See [VER35l](../specs/VER35l-native-outer-diagnostic.md) and #21205.
