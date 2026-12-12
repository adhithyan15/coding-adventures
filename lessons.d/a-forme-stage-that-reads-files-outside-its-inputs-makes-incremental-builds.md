---
category: TypeScript / JavaScript
---

# A Forme stage that reads files outside its inputs makes incremental builds publish stale pages

While building the products docs sites (PF-021) we edited a spec that a docs page
renders, ran `forme build` without `forme clean`, and the old page was published
again. The edit never reached `dist/`.

Why. Forme caches a stage by the revisions of its declared inputs and its
configuration. The products render stage declares `storage:read` and reads files
that are not pipeline inputs (docs sources under `code/specs`, package READMEs,
the manifests and spec JSON the generated pages count, `data/pages`,
`data/wayback.collection`, the stylesheet). A stage with capabilities is never
cached itself, but its output revision is derived from its input revision, so the
downstream `emit` stage saw "nothing changed", took a cache hit and rewrote the
previous pages. `ExternalStateManifest` / `Stage.externalState` is the mechanism
that would make an external read visible, and it is restricted to source stages
(`consumes: Void`). The build id did not change either: it is a function of the
declared inputs, not of the bytes written, so even `forme build --report` did not
show that anything differed. The same latent bug already affected the prose pages
and the wayback collection; it only went unnoticed because CI always builds clean.

Fix used here (small, local): `repo-state.ts` hashes the repository state (HEAD,
`git diff HEAD`, untracked paths) and `forme.config.ts` passes it in the render
stage's configuration, so the cache key changes whenever the files change. It is
conservative (any commit invalidates the cache) and the only way to be right
without a kernel change.

Do differently. A stage that reads anything the orchestrator does not know about
must put a digest of it in its config, or be given a real input. The proper fix
is kernel-level: let any stage declare `externalState` (or accept a second input
port fed by a source stage that lists the files it will read), and fold the
external-state revision into the build id. Until then, a Forme site that renders
from files outside its sources needs `forme clean` before a local rebuild, or the
digest trick above.
