# Verify and restore historical evidence

This change adds a bounded, standard-library verifier/materializer. It does not
add the large research epochs to this checkout. The hybrid publication separates
code and small fixtures in Git from individually available bulk artifacts on
Hugging Face, with immutable revisions and SHA256 manifests in follow-up PRs.

The logical evidence contract remains byte-exact: old inventory bytes, weights,
source quotes, predictions, captured native binaries and standalone ZIPs must not
change. Historical runtime trees are stored as indexed ZIPs. The verifier checks
all indexed loose payloads and every archived runtime member before restoring
anything. It never imports or executes captured code.

After obtaining a complete, checksum-verified evidence epoch explicitly, run:

```sh
python -S evidence_storage.py --evidence /private/evidence --epoch source-million-v1
python -S evidence_storage.py --evidence /private/evidence --epoch source-million-v1 --restore /private/new-runtime
```

Restoration requires a fresh private output directory. Wrong bytes, missing or
unexpected members, unsafe or duplicate paths, symlinks, duplicate JSON keys,
archive bombs and overwrite attempts fail closed. The four recognized epoch
names are source-million-v1, full-million-curriculum-v1, layout-repair-v2 and
showcase-v2. This support does not mean those epochs are already published.

CI uses injected in-memory fixtures and temporary directories, with no NumPy,
JAX, download, credential or remote service. Capability declarations and central
dependency policies are unchanged. Generated service interfaces and complete OS
confinement remain documented gaps. Replay proves computation, not medical truth.
