# Historical runtime storage

A stored evidence set keeps its **complete captured runtime** in
`runtime-snapshot.zip`, indexed by `RUNTIME_STORAGE.json`. The tool supports four
sets: `source-million-v1`, which this change stores, and
`full-million-curriculum-v1`, `layout-repair-v2` and `showcase-v2`, which arrive
in follow-up changes. All original file bytes, logical paths and original
inventories are unchanged. The original standalone training, replay and showcase download ZIPs are also unchanged. Current active
capability package labels were corrected separately; the archived old labels
remain historical invalid metadata, not retroactively schema-valid applications.

From this directory, verify every original logical payload of one evidence set
using only stdlib:

```sh
python3 -S evidence_storage.py --evidence evidence --epoch source-million-v1
```

Without `--epoch`, the tool verifies all four sets in turn and fails at the first
one that is not present:

```sh
python3 -S evidence_storage.py --evidence evidence
```

Restore an exact historical runtime into a fresh private directory:

```sh
python3 -S evidence_storage.py --evidence evidence --epoch source-million-v1 \
  --restore /absolute/existing-parent/restored-source-million
```

The captured code is then under `restored-source-million/frozen-runtime/` (for
`showcase-v2`, under `runtime/` in its output root). The tool never imports or
executes it. It refuses existing output
roots and verifies all loose evidence and archived member bytes before creating
output. For exact historical continuation, use restored code and the originally
pinned local dependencies/binaries. Active code is a different software epoch.
The existing downloadable archives already include their original runtime paths.

Original inventories describe a **logical view**, not today's physical tree.
The storage index binds the unchanged inventory and new archive. The verifier
reconstructs that logical view, checks every payload, and rejects extra or missing
physical files other than original explicitly excluded metadata/Python caches.
Archive hashes establish integrity relative to this checkout; they are not a
signature, approval of the captured code, or clinical validation. The schema and
repository-wide capability scan have no new exclusions or ledger exceptions.

Filesystem access is assembled only at the CLI using the parent application's
existing read/list/create/write capabilities. The validation core accepts an
injected source; it does not acquire host authority. Generated filesystem
interfaces and complete transitive effects analysis remain gaps. Private output
and digest checks assume a trusted local checkout and parent directory; they do
not provide confinement against a concurrently hostile filesystem writer.

For the recorded walkthrough, the unchanged external showcase ZIP remains the
simplest self-contained download. The `showcase-v2` evidence set's `index.html`
works without runtime materialization; restore runtime before using commands in
its captured presenter guide. No new inference or training was performed for this
storage migration. Clinical review is still pending.
