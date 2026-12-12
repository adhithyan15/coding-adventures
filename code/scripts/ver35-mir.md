# Installed compiler MIR diagnostic

ver35_mir.py captures actual compiler-lowered MIR text from the admitted
wasm-leb128 crate. It reuses archive/Git/export correspondence and the offline
Rust1.100/x86_64 compiler lifecycle. No Cargo, package build script, arbitrary
flags, native linking or produced-code execution occurs here.

    python3 -I /trusted/main/code/scripts/ver35_mir.py --selftest \
      --toolchain /trusted/rust-1.100.0-x86_64-unknown-linux-gnu
    python3 -I /trusted/main/code/scripts/ver35_mir.py \
      --package code/packages/rust/wasm-leb128 --version 0.2.0 \
      --source-revision EXPECTED_COMMIT --git-dir /trusted/candidate/.git \
      --artifact /trusted/download/wasm-leb128-0.2.0.crate \
      --toolchain /trusted/rust-1.100.0-x86_64-unknown-linux-gnu
    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_mir.py

The fixed selftest accepts no candidate context. Installed capture admits one
immutable archive snapshot before build tools, stages its original bytes plus
the fixed valid fixture and runs that positive premise first. Input counts and
bytes are reserved before tool snapshots. Only emit=mir and the output names
change from the corresponding rlib profiles. Both run as nonroot in read-only,
offline, capability-free roots with bounded noexec output and verified cleanup.

The diagnostic records exact raw MIR, input/tool/image/invocation identities
and source/export correspondence. The five-line compiler transport stays at
1MiB with aggregate decoded output512KiB. Success requires exit0, empty stdout/
stderr, bounded strict UTF-8, the pinned human-consumer warning prefix, final
LF and no ASCII controls except tab/LF. This checks the envelope only. It is
deliberately not a semantic MIR parser: nonsense inside a matching envelope
still carries capability verdict not-evaluated and completeness not-established.

The compiler says this is human-readable, unstable output. Pretty-printed paths
do not establish unique definition identities, complete callable inventory,
trait/callback/dispatch/dependency closure or effects. A future checker needs
structured compiler interfaces and real definition identities, independent
declared/static/observed agreement, generated interfaces and full artifact/
evidence/policy binding. Compiler/source/runtime authenticity, source-to-binary
correctness and hardware approval remain separate. The compiler/exporter share
an identity; build receipt is not authenticated. Eligibility is not evaluated.

Keep detailed live output local. Future static CAS02 persistence needs a new
reviewed profile; the seven-role runtime diagnostic store is unchanged. No
registry upload, account/key operation, owner approval or qualified release
receipt is introduced. F13 stays unavailable. See VER35z and #21230.
