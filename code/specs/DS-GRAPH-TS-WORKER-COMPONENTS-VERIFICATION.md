# TypeScript WorkerGraph connectivity reads — bounded local verification

## Source and scope

This item stacks on independently verified `warehouse/typescript-graph-worker-traversal-reads-stack@88ed2a71747d8a302047f88781cd3e4f2ec4f999` and reviewed spec-first [DT00M](DT00M-typescript-graph-worker-connectivity-reads.md) commit `fe872d187081fbcfabc9453d2ff23501f42fde92`. Fresh `origin/main` was `2830232de8af7b334c99fd9de25999d458bbdebd`, without WorkerGraph source overlap. Parent proxy/runner/wire blobs were `ce7a5b6f`/`b94040ae`/`3810efb4`; ordinary algorithms and Graph remain `fb5c62b2`/`810da224`. Only the opt-in worker subpath gains asynchronous connectivity/component reads.

## Executed local package evidence

- Node `v24.22.3` graph `bash -e BUILD` passed 202/202 tests; source-mapped coverage was 97.95% lines / 95.55% branches / 99.09% functions. BUILD log SHA-256: `102dcb9665ea279c240c2b7e4a6da1e65118986278e10dfb4386dd6b5ce5d25d`. The same final log records strict packed NodeNext graph plus disjoint-set consumer PASS and clean `npm ls --all`. Graph and disjoint-set `0.1.0` tar SHA-256 values were `be9660dffb689e7a0cdd60ccf705c7cbe103672041b86f2d6b7c1a302876b13a` and `c9f5a7ac02a701c3d384959ae79276897abd34eefbd105a77dff9a7416f982ff`. This is local tarball closure, not publication.
- Both representations passed all 64 three-node undirected edge-presence states including self-loops and zero-weight edges. Independent ordered adjacency-map expectations preserve node/neighbor insertion for stable collation ties. Existing 64 fixed-seed ×32-action and 256 checked-in 64-byte replay histories per representation now check complete components and connectivity after each history. Corpus SHA-256: `b800358676d82af1d53584d912dc710f4ffc570428c2091480ce2fa9bfc75a92`. Direct tests compare each representation to unchanged ordinary algorithms, including empty graph, isolates, deletion/re-addition, `é`/`e\u0301` ties, and caller mutation of returned nested arrays. Reads do not advance revision.
- Each representation passed 32 five-call mixed remove/add/components/connectivity/snapshot histories against finite serial orders with response-before-invocation constraints. The checker rejects an executed wrong component order and an in-domain staggered post-delete stale component result. Logical calls originate on one proxy thread; the owner is a distinct Node worker.

## Repository and review gates

The rank-130 graph changelog shard passed scoped and global compiled `doc-shard-cli --check`. `sync-boundary --check` passed (log SHA-256 `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`). `validate-corpus` passed 210 cases/328 files with zero conformance runs (log SHA-256 `7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).

Normal validated Go1.26.1 plans ran on disposable full-tree commit `6fc71ea5438dc6b4a90a1bebba08d2af1c252a8c` at tree `2fd2830dff7f07fb489ef5b270bb2eeebbbb9530`, byte-identical to the eleven staged scoped paths before this receipt-only plan pin. Feature-only `-diff-base fe872d18` discovered 6,536 packages/2 affected, passed orphan validation, and selected zero of 33 special jobs including optional build-tool and neural conformance (plan JSON SHA-256 `3835acae4158ea3e1fbb162471a65de67dac7dab7b9d61372b27fe686df14179`; log `d658ce0737b6bf71fd35083d7a6180f54fcd3228a9fe9b386f8d314d2afff2e7`). Combined versus main `2830232d` discovered 6,536/10 affected and selected only `human-language-corpus=true` among 33 special jobs because the parent stack changes shared `doc-shard-cli` source; optional build-tool lanes stayed false (plan JSON SHA-256 `4789a3a8abb5b281cc64089e69d710888b22aa91cf4b446215d0cff0b138130d`; log `9aed9d902ac20ca42eed6105cc0918b51dd4ff98224b33632842224dbeb58406`). Plans report selection, not executed BUILDs or hosted CI.

Independent source, model, gate, and changed-content security review passed at exact staged tree `60ab0ea3d406e454ad6be8af0d1248d48f915b2a`. CI-S19 exact-history/trigger gates, warehouse upload, and remote blob/tree verification remain pending.

## Limits

Bounded serial-order SAT is feasible; no solver was run. Finite histories do not prove all schedules, liveness, fairness, or cache behavior. Message passing does not make a shared `Graph<T>` thread safe. No native Windows BUILD, hosted CI, PR, merge, or public publication is claimed. Stable object-label IDs and browser workers remain separate.
