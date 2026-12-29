# Java ConcurrentGraph owner — bounded release-stack verification

## Source and scope

This opt-in owner is restacked on independently verified
`warehouse/java-helper-release-edge-stack@97e96b94cbd08aa32a9d120765fef023e3bfe699`.
The reviewed DT00G spec-first commit is `2b5471b6d774707ca175859cc8ef77d2cf8ea3f5`.
`Graph.java` blob `3f8e8a27c1b7f82c1bd380e7542117f29c42fc23` and
`FrozenPropertyValues.java` blob `8d46c64774e74aecb7199b93e87f52c0f3fc0466`
are unchanged. The seven package feature blobs were transplanted byte-for-byte
from historical independently reviewed `a92897f1`, without its old base or
unrelated iterator/weighted-algorithm stack. Main was
`d93943b19d2ac17868d326181dfe52893d71da02` at restack selection.
The DT00G copy-cost note now includes outer property entries.

The private shared monitor covers one `Graph` state for copied handles. Inputs
are frozen before lock acquisition; each write clones, mutates, then publishes
only after success. Returned snapshots and collection results are detached.
The fixed failure probe is package-local and runs no caller callback under the
monitor. Ordinary `Graph` retains its sequential API.

## Renewed local evidence

- Temurin JDK 21.0.13.1+2 archive SHA-256
  `bb8a93f9ae6e7a693b2b721e85dbeff26ae1a77447985a8d7afcdd9c7cf6222e`
  and Gradle 8.14.3 archive SHA-256
  `bd71102213493060956ec229d946beee57158dbd89d0e62b91bca0fa2c5f3531`
  were verified. `gradle --no-daemon --no-build-cache --max-workers=1 test check jar`
  passed **24/24** package L0 groups. The new owner tests include 128 seeds ×
  64 independent nested-map model actions, 256 finite byte streams × 64 replay
  actions, 128 four-worker barrier histories checked against admissible serial
  orders with real-time precedence, a staggered distinct-thread schedule, and
  executed impossible/skipped-write/shallow-alias/lock-held controls. BUILD log
  SHA-256 `6ab2fa92d06625b08697b9e5e8f533b5f1265b7b1b24512e00db3857ef28af8d`.
- The package-owned `verification/check-external-consumer.sh` copies the JAR
  into a fresh directory, compiles `ExternalConsumer.java` with JDK21
  `-Xlint:all -Werror`, and runs copied handles, detached snapshots, traversal,
  weight and nested-value ownership. JAR SHA-256
  `43b2d70fbcfedc97fc2edc4afd50f9364fafbf7839bf86a3cd6749cd687722d1`;
  consumer output SHA-256
  `93b33ea9ac971192a2fd1d7ec6734a02a93301a4a260820c96dd9cfd2cccf992`;
  fixture source SHA-256
  `07096dd4fd436df67b0c89cad66eddb307ac1784b179a4178cb18344dd374cd9`;
  script SHA-256
  `61ba2ee2d8fa8bd2369a845039d6f7714abad78782babdde5ae7390268d1dd45`.
- Strictly compiled `doc-shard-cli --check code/packages/java/graph/CHANGELOG.md`
  and global `--check` passed. CI-S20 found no new violations (log SHA-256
  `abbbdfc5a072eb57b883a21272a62187b1c8dfbfdb03c20921a8da3117268438`);
  stale Rust/Mosaic monolithic-baseline warnings are inherited from main.
  `sync-boundary --check` passed (log SHA-256
  `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`).
  `validate-corpus` reported valid, 210 cases/328 files and zero conformance
  runs (log SHA-256
  `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
- Disposable complete-tree sim commit `50930121503ad8b16628f3ed54e1b3d9992b5cdb`
  (tree `a2a451e904904349dc835adb5a57d3f4a14795dd`) held these ten
  changed paths before final receipt pinning. Normal validated Go `-emit-plan`
  with `-diff-base 2b5471b6` discovered 6,537 packages, marked one changed/
  87 affected, passed orphan validation, and selected zero of 33 special jobs,
  including optional Java/Kotlin/Dart/neutral conformance. This is package
  planning, not 87 BUILD executions. Feature plan log SHA-256
  `4d38d6ef56c5a913e662849518cefb1ef687fe7951a41af190a93b575bf20218`;
  JSON SHA-256
  `c7ce94c0c73fed781f481559ac5f1df596d2cb3d30251db2cb113d0aa751a34a`.
  The same sim with `-diff-base d93943b1` (fresh main, reconfirmed after
  validation) discovered 6,537 packages, marked three changed/111 affected,
  passed orphan validation, and selected all 33 special jobs because the
  stacked edge release contains a `ci-gates.json` self-change. This combined
  release-stack plan is not the owner feature-only selector result and does
  not mean 33 jobs executed. Combined log SHA-256
  `7d50b2cca2506512951bbabf3fc2027eb23556715a8817c97307036d0ceeee4c`;
  JSON SHA-256
  `35429c1e239f849afebfbf53aad7a54775f7d93b66cfa3d3bccb3dd655af53`.
  Independent exact-tree correctness and security review passed at staged tree
  `15b729f40adc961ede90b001968a92aaf387101c`. Warehouse upload and
  remote tree/blob verification are pending.

## Bounds and release state

The finite model, replay and actual OS-thread histories are bounded evidence,
not proof of arbitrary Java schedules, lock fairness or cache behavior. A
finite SAT encoding of small graph states and serial orders is feasible, but
no solver has been run for this restack; the independent serial search is the
executed bound. Native Windows, public publication, hosted CI, PR and merge
are not claimed for this owner branch. Its edge ancestor is in the single-PR
release queue; no second queue request is being made here.
