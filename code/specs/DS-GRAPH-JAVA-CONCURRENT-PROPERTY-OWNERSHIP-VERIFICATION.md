# Java graph property ownership boundary — local verification

## Exact scope

This bounded item starts from `warehouse/java-graph-edge-identity-latest-main`
`c00fdc99218ff1fd26fab10cd578cdd26ea6906f` (`Graph.java` blob
`3f8e8a27c1b7f82c1bd380e7542117f29c42fc23`) while `origin/main` was
`493759559135b6e7918a314e9dc0a46404a3f1ed`. Reviewed DT00F spec-first
commit: `cf3c74cdfba73a500a70ddd53ca85c11cce266dd` at tree
`ada2c9c2c1658605ccee81746f6671a6dbdb3973`.

The ordinary `Graph` implementation and its public API are byte-unchanged.
This item adds only a package-private recursive property freeze helper, test
cases, and a changelog shard. It does **not** deliver `ConcurrentGraph`, a
thread-safe graph, detached owner snapshots, or a public package contract for
the helper. The historical owner candidate `b4913a71` retains nested mutable
values and depends on weighted/iterator classes absent from this base; it is
evidence of the hazard, not transplanted source.

## Executed local checks

- JDK 21.0.13.1+2 Temurin distribution SHA-256
  `bb8a93f9ae6e7a693b2b721e85dbeff26ae1a77447985a8d7afcdd9c7cf6222e`;
  Gradle 8.14.3 `--no-daemon --no-build-cache --max-workers=1 test check`:
  **15/15** graph tests pass. The new tests compare 256 seeds × 64 generated
  nested-value actions against a direct scalar/tree model, exercise alias
  reuse, cycles, unsupported arrays and mutable numbers, insertion order,
  exact depth/output limits, and execute an outer-map-only shallow-copy
  mutant that the independent expected tree rejects. The test count includes
  ten prior graph tests. Exact final BUILD log SHA-256:
  `edce992b94a3ce89176b822667c8c0d3c94fe680e2c65dda19ef390ffadd6bf7`.
- A copied `graph-0.1.0.jar` compiles and runs a separate package-local JDK 21
  consumer for edge identity and the internal helper. This is not a public
  external owner consumer. JAR SHA-256:
  `274811ae0ed32860788852a29c0e506a02adecb6aea6f5f790d4a8531ceaf655`;
  consumer output SHA-256:
  `83a78bd6318386448d48563255823d24612165e15590ca9f4bf05dfabfaa2139`.
- `sync-boundary --check` passes (log SHA-256 `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`);
  `validate-corpus` reports 210 cases/328 files, status valid, no conformance
  execution (log SHA-256 `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
  Scoped strict TypeScript compilation of `doc-shard-cli` and both scoped/global
  compiled `--check` passed after the new rank-60 changelog shard. A broad
  `npm run build` for the doc tool package fails on unrelated unbuilt
  `paint-vm-svg` TypeScript dependencies; the scoped CLI check is the gate used.
- A disposable full checkout sim commit
  `f2817623001d9240956218c6d5dc43465f73ae61` (tree
  `cf35e135897972ecfad2b3c8a34270f1e92c80fd`) carried the same six
  changed paths before receipt pinning. Normal validated `-emit-plan`
  with `-diff-base cf3c74cd` discovered 6,536 packages, marked 87 affected,
  and passed orphan checks. All 33 special jobs were false, including the
  neutral/Java/Kotlin/Dart build-tool conformance lanes and neural
  conformance. The plan selected Java and Kotlin package needs; it did not
  execute those BUILD commands or hosted CI. Plan JSON SHA-256:
  `c88d9ed7b4230327453af276a16fd584a88596dd625038451b17f0c660bfcebe`;
  final rerun log `/dev/shm/java-property-tools/plan-final.log` SHA-256:
  `5e471017c8666007dd723a4ed2d6da8204fd6454e8f84d6ee0f3cd89547afe79`.
  CI-S19 exact history scan and independent remote review: pending.

Independent source, test, boundary, consumer, and selector review **passed** at
staged tree `01e7727b9a5ae60a455fca40aad491584ebc76a9`. The durable
warehouse push and remote tree verification remain pending.

## Limits and next work

Recursive input containers are copied outside any owner monitor. The caller
must not mutate them concurrently during copying. The helper rejects depth
over 64 and more than 10,000 visited values/map keys, counting repeated
aliases on each expansion. No real-thread owner schedule or race proof is
claimed. SAT was not run for this helper: object identity, arbitrary Java
collection implementations, and scheduling exceed a useful finite solver
claim here; DT00F reserves bounded model/SAT exploration for an actual owner.

Next: implement an opt-in `ConcurrentGraph` on a separately source-pinned
Java graph stack, freeze every property ingress before its lock, ensure
detached snapshots and copied handles, and run JDK 21 BUILD, independent
model/replay, actual-thread histories, and a public external JAR consumer.
Do not infer completion of that owner from these helper tests.
