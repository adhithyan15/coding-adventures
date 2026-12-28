# Choice reference collection preflight

Prepared only; no native reference process has run. `collect_choice.py` is an owned copy of the independently reviewed forward V2 collector, with new frozen pins/profile labels, an explicit `--run` guard, closed bounded fixture admission and complete preflight identity checks. It never imports or changes old collector globals. `host.py` is byte-identical to the prior bounded host. The matcher executable is reused by its explicit absolute path and hash; only matcher source/identity metadata are copied here. No tools are installed or built.

The exact source/model/input checkpoint is `71bfa4ed551c7a99e9358f7fcd0edeb648a3a5f3`. Both inputs retain 21 patterns and 9,546 scope/text cells. Frozen input hashes are checked before either frontend runs. Read-only preflight verifies the new source manifest, closed case schemas, safe unique ids, UTF-8 spans, positive recursive equal widths, aggregate case/text/query caps, all111 Rosie runtime files and old driver/library/compiler/matcher identities plus matcher linked dependency files. The compiler and matcher are invoked only through the unchanged bounded host, with pinned absolute tools, an explicit environment, shell disabled, finite input/output/time/CPU/memory/stack/descriptors, concurrent output drains and kill/reap. This is an application host boundary, not a filesystem/network sandbox or loader-authenticity proof.

The original framing and strict compile-refusal validator are preserved; pure helper AST identities and host byte identity were checked after formatting. Ruff check and format check pass on the owned collector. Compiler refusals are distinct from no-match and appear as discrepancies; API/process/unknown frame failures abort with retained raw input/stdout/stderr instead of manufacturing successful null spans. No existing observation destination can be overwritten. All expected-vs-observed discrepancies are retained unchanged. Attempted scope cells are recorded separately from successfully observed cells. The fixed-width adapters and synthetic/no-performance limitations are explicit. Inputs must never be repaired to fit observed output.

Review `collector-v2-source.diff`, `collection-source-manifest.json`, `reference-identities.json` and `preflight.json` before approving the explicit native invocation:

```sh
python3 /workspace/safex-research/fixed-width-choice-parity/collect_choice.py --run
```

Default invocation checks only source/data/tool identities and starts no native process. No production repository source/worktree was changed. Previously frozen nonliteral inputs, observations, tools and manifests were read only.

Final postflight repeats complete preflight (both input pins, closed model/schema admission, owned source files and tool/runtime/dependency identities), then checks the collection manifest SHA against its entry value. Per-frontend output messages explicitly remain postflight-pending; only successful final postflight writes `postflight.json` and prints COMPLETE. A failed postflight retains raw/derived outputs and raises rather than claiming a complete observation.
