# R0b finite source-built reference evidence

The immutable independent case fixture was authored before reference execution,
without parsing source to compute expectations. The separate reference collector
compiled 111 sources unchanged using Rosie v1.4.1 commit
`24dd25e12e650595bb9d37e2d4d12eb45408487a`, then performed 7,996 native prefix
queries and derived 5,370 scope/text cells with zero differences from that
fixed-literal model. The offline Rust tests compare the checked CPU frontend
with those same observed spans and separately validate independent IR spans.

This was a local exact-revision library build with the Rosie CLI disabled,
not an official prebuilt executable. `rosie_match2` provides AtStart prefix
matching. Search is the first successful native prefix at a UTF-8 boundary;
WholeText retains the byte-zero prefix only if it reaches the input end. Those
host adapters are justified here because every admitted expression denotes one
nonempty fixed literal. They are not general PEG choice/repetition semantics.

`manifest.json` binds the independent and observation fixtures and every file
here. The deterministic `raw-frames.json.gz` bundle contains all 333 original
input/stdout/stderr byte frames encoded in base64, with their per-frame hashes.
The raw frame checks were independently reviewed outside the shipping library.
`build-identity.json`, `acquisition.json`, build log, target closure and notes
retain source/submodule/compiler/runtime-file and selected loader identities.
That selected loader inventory is not an exhaustive dynamic-loading audit.

Collector, case authoring, driver, acquisition and build source are retained
verbatim as inert `.txt` files. They are not executable entry points, Cargo
build scripts or runtime providers; the library/tests never invoke them.
Manual reference reproduction is a separately authorized development action
with its own host authority. Original native/Lua binaries and source archives
remain outside the package, so this is not a self-contained reproducible-build
archive. Recorded process resource limits were not a filesystem/network sandbox.

These finite synthetic observations establish neither usage/feature coverage,
general compatibility, performance nor an independent proof of the upstream
implementation. The source grammar remains the same narrow R0a profile.
