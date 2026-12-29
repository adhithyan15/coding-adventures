# TypeScript WorkerGraph cycle read — bounded local verification

## Source and scope

This item stacks on independently verified `warehouse/typescript-graph-worker-components-stack@72328ac59f2877ecb929288d48e92c2c44001504` and reviewed spec-first [DT00N](DT00N-typescript-graph-worker-cycle-read.md) commit `f85cf8812927a9ec9023773af1969643b4425b41`. Fresh `origin/main` was `2830232de8af7b334c99fd9de25999d458bbdebd`, without WorkerGraph source overlap. Parent proxy/runner/wire blobs were `21b8b564`/`66246043`/`34b091d7`; ordinary algorithms and Graph remain `fb5c62b2`/`810da224`. Only the opt-in worker subpath gains an asynchronous cycle read.

## Executed local package evidence

- Node `v24.22.3` graph `bash -e BUILD` passed 208/208 tests; source-mapped coverage was 97.96% lines / 95.59% branches / 99.10% functions. BUILD log SHA-256: `581891fcdde5979c23123a1040c621aa34d50004ade4fe1612585cc4e75052ca`. The same final log records strict packed NodeNext graph plus disjoint-set consumer PASS and clean `npm ls --all`. Graph and disjoint-set `0.1.0` tar SHA-256 values were `a1798aac05bbce53b7e1465e284c491d93c24facf816851376ee63acc20103c2` and `c9f5a7ac02a701c3d384959ae79276897abd34eefbd105a77dff9a7416f982ff`. This is local tarball closure, not publication.
- Both representations passed all 64 three-node undirected edge-presence states including self-loops and zero-weight edges. Independent structural union-find expectations use one canonical stored endpoint pair per edge. Existing 64 fixed-seed ×32-action and 256 checked-in 64-byte replay histories per representation now check cycles after each history. Corpus SHA-256: `b800358676d82af1d53584d912dc710f4ffc570428c2091480ce2fa9bfc75a92`. Direct tests compare each representation to unchanged ordinary algorithms for empty, forest, triangle, self-loop, NUL/tied labels, and deletion/re-addition; reads do not advance revision.
- Each representation passed 32 four-call mixed add/remove/cycle/snapshot histories against finite serial orders with response-before-invocation constraints. The checker rejects an omitted cycle and an in-domain staggered post-delete stale `true` result. Logical calls originate on one proxy thread; the owner is a distinct Node worker.

## Repository and review gates

The rank-140 graph changelog shard passed scoped and global compiled `doc-shard-cli --check`. `sync-boundary --check` passed (log SHA-256 `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`). `validate-corpus` passed 210 cases/328 files with zero conformance runs (log SHA-256 `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).

Normal validated Go1.26.1 plans ran on disposable full-tree commit `b64ccca01d9ade83068bc58a5437e17565f40be2` at tree `22c3fadddcbbf8fbdc564139c51ea374e003af49`, byte-identical to the eleven staged scoped paths before this receipt-only plan pin. Feature-only `-diff-base f85cf881` discovered 6,536 packages/2 affected, passed orphan validation, and selected zero of 33 special jobs including optional build-tool and neural conformance (plan JSON SHA-256 `162e16d766fdcd08524a592f6145a46f4f402cd92dbac1ca5b451be4dd99fd66`; log `2181569e649a69b2769f820644a44bd652b7721d76d447d5d06e2199926e3d40`). Combined versus main `2830232d` discovered 6,536/10 affected and selected only `human-language-corpus=true` among 33 special jobs because the parent stack changes shared `doc-shard-cli` source; optional build-tool lanes stayed false (plan JSON SHA-256 `4789a3a8abb5b281cc64089e69d710888b22aa91cf4b446215d0cff0b138130d`; log `cf0ffe89ec80f817bdc14039861c644b4f207e5902a4be37b7c98e1e75ca61ea`). Plans report selection, not executed BUILDs or hosted CI.

Independent source, model, gate, and changed-content security review passed at exact staged tree `70aa9d62d256aa0d2b645ae040d6ca7ed322163e`. CI-S19 exact-history/trigger gates, warehouse upload, and remote blob/tree verification remain pending.

## Limits

Bounded serial-order SAT is feasible; no solver was run. Finite histories do not prove all schedules, liveness, fairness, or cache behavior. Message passing does not make a shared `Graph<T>` thread safe. No native Windows BUILD, hosted CI, PR, merge, or public publication is claimed. Stable object-label IDs, browser workers, and weighted path algorithms remain separate.
