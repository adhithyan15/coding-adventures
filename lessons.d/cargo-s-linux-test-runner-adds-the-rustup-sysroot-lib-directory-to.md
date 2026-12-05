---
category: Supply chain & CI pinning
---

# Cargo's Linux test runner adds the Rustup sysroot lib directory to LD_LIBRARY_PATH

A D174 pilot on `feat/vos-d174-prebuilt-harness` at `b08595e43d4f3671e8b4f24ce42843626ada4ab7` reached the positive Cargo invocation. Cargo emitted one `warrant_evidence` compiler-artifact event (`fresh=false`, `features=["ghost"]`, test profile `opt-level=3`, debug assertions and overflow checks enabled) and `build-finished: success`. The supervisor then refused the runner's `LD_LIBRARY_PATH` before issuing its one-use launch permit. The exact refusal was `Cargo added a runner search path outside the target tree and pinned toolchain (ld_library_path)`. The harness did not receive a launch permit: there was no positive TAP or new manifest, and no negative controls, coverage command, or CC08 run.

The original runner environment was cleaned with the private handoff after the refusal, so its individual path entries were not retained. A separate, disposable native Cargo fixture reproduced the runner hook with Cargo/rustc 1.100.0, no explicit `--target`, a target-specific native runner, and one passing `harness=false` test. The runner wrote only its executable/arguments and `LD_LIBRARY_PATH`; it did not dump the environment. With an empty inherited loader path, Cargo supplied, in order:

1. the fixture target's `target/debug` directory;
2. rustc's exact `--print target-libdir` (`<sysroot>/lib/rustlib/x86_64-unknown-linux-gnu/lib`); and
3. `<sysroot>/lib`.

The first two roots were already admitted by the D174 guard. The third root is the reproducible unapproved addition and explains the VOS refusal; because the failed VOS runner environment itself was not retained, do not describe the original rejected string as directly captured. The fixture and compiler-fact outputs are retained locally at `/tmp/vos-d188-cargo-runner-e7iSUE/`.

The fixture's exact Cargo-added values were:

```text
/tmp/vos-d188-cargo-runner-e7iSUE/target/debug
/home/agent/.rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/lib/rustlib/x86_64-unknown-linux-gnu/lib
/home/agent/.rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/lib
```

The paired compiler facts were the sysroot
`/home/agent/.rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu` and the
target-libdir shown above. The D174 implementation must obtain both from one
existing guarded query,
`rustc --print sysroot --print target-libdir --target <host>`, with the existing
30-second query deadline, 64 KiB output cap, and process-tree cleanup. Parse
exactly two nonempty absolute UTF-8 lines in order; accept CRLF line endings but
do not trim whitespace or canonicalize a spelling into a match. After checking
each path component for links/reparse points and verifying canonical identity,
after the existing target-tree and exact target-libdir allowances, the only
additional unmatched path permitted is at most one exact absolute lexical
`<sysroot>/lib` entry in native Linux `LD_LIBRARY_PATH`. It may be absent. Keep
the current baseline spelling/order checks and reject query spellings that
path construction would normalize, sibling/subtree paths, aliases, duplicates,
`PATH`/`DYLD_*` additions, and all Windows/Darwin additions.
The normative D174 text records this boundary; its source change still needs
focused negative tests and independent review before another VOS pilot.

Keep loader validation exact. Any policy change must obtain the sysroot from the selected rustc under the existing bounded process supervision, validate the precise native directory, and admit only that exact Linux `LD_LIBRARY_PATH` addition. Preserve original entries and order; reject empty entries, aliases, arbitrary prefixes, `PATH` changes, and additions to other loader variables. Add controls for the exact approved path and for sibling, relative, symlinked, reordered, and unrelated paths before another pilot. This observation is about Cargo 1.100.0/rustc 1.100.0 on this Linux host; it establishes neither Windows behavior nor compiler authenticity.

The pilot cleared the tracked manifest before failing. After confirming the guardian tree was quiescent and the D174 lease state was `IDLE`, restore only the tracked manifest from the exact branch head. Its restored SHA-256 was `0470265162ccc5bec8ed627b2532183c738cbdeb4a94fb7f7527aa36cb91999d`. Preserve the incomplete diagnostic bundle and raw process logs; do not convert this failed prelaunch into evidence or automatically retry it.

The failed-run logs are retained at `/tmp/vos-d174-pilot-b085-XPOzQj/` and the
incomplete Cargo projection at the private lease path
`.git/vos-d174-locks/run-76b4c43eca8227da0e0ce055337ecadf/`. The initial
preflight-only attempt, which lacked `/home/agent/.cargo/bin` on PATH and
refused before dispatch, remains at `/tmp/vos-d174-pilot-b085-gfRNU3/`; it is
not a second evidence attempt.
