# VER35o — Independently admitted installed codec compilation diagnostic

**Work item:** [#21213](https://github.com/adhithyan15/coding-adventures/issues/21213).
**Parent:** VER35e/f/j/n, #21172/#21183. No qualified build receipt is introduced.

Add a separate installed-codec entry accepting exact archive input, expected
package/version/source revision, trusted Git metadata and trusted toolchain.
Validate expected canonical metadata and the sole supported wasm-leb128 profile
before archive/Git/compiler tools. Compose bounded archive inspection, raw Git
source admission and closed source/export correspondence. Never take expected
source identity from the archive itself, execute candidate configuration or
fall back to another packaging/compiler profile.

Snapshot once and retain the inspected immutable member bytes through staging;
do not re-open the archive after checking its identity. Stage only those
admitted members under /input/codec, with fixed canonical image paths and no
host archive extraction. Preserve the byte/file/aggregate staging limits,
refusing collisions and unsupported names. Record every staged installed input
digest/length and the exact inspected archive/source/declaration identities.
Reserve the admitted input byte/file counts before snapshotting toolchain files.
Separate trusted-tool selection from the fixed selftest input assembler, so
unused selftest sources do not enter the installed compilation root.

Extract private compiler-session mechanics from the fixed selftest. Its public
entry must still accept no candidate/source/command. The separate diagnostic
uses only one new closed installed-codec profile: fixed source
/input/codec/src/lib.rs, crate name wasm_leb128, output /out/codec.rlib, explicit
trusted sysroot and the same fixed direct rustc settings. No Cargo/build script,
registry, candidate flags or produced-code execution/native linking. Run only
inside the no-network/read-only/nonroot/capability-free/no-host-mount compiler
root with bounded noexec output, deadlines and verified owned-resource cleanup.

The new profile emits the same bounded compiler frame and requires exit0, empty
diagnostics and nonempty ar-format output. Shared cleanup admits only the new
fixed installed-codec suffix in addition to the three fixed control suffixes.
The fixed selftest still runs its positive/type-error/EROFS cases; no caller
success flag or candidate data may choose its expected control behavior.

Return a versioned diagnostic recording source/export correspondence, expected
package/version/revision, archive/declaration/member identities, trusted-tool
snapshot identities, image and fixed invocation, and exact raw compiled output.
Compiler/exporter share the unprivileged identity: these are untrusted build
observations, not an authenticated receipt or source-to-binary proof. Unknown
tool/runtime authenticity, output interpretation/reproduction, installed native
execution, strict syscall semantics, static/generated-interface/evidence/policy/
owner binding remain required. F13 stays unavailable.

Tests use harmless real Git/archive fixtures and fake compiler lifecycle:
expected identity/drift refusal before host build tools, no arbitrary profile,
one-snapshot staging, fixed names/arguments, bounds/collisions and cleanup/failure
regressions. A live local run compiles only the already inspected known codec
archive; do not create a new host-packaging or host-compilation bypass. Retain
detailed evidence locally. Independent security review before push. No exploit,
registry publication, credential/key/account operation or qualification pass.
