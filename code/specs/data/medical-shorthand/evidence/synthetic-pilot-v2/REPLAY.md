# Replaying the original rejected experiment

This is the unchanged experiment recorded before the teacher-registry loader
was replaced with declarative pins. Its original software hashes and raw
outputs are retained. A current-software replay must reject the software-pin
mismatch; do not edit the original run/bundle manifests to silence it.

The original application source is available in Git tree
`a0047d7b63306b155924d87bee1e9463b4ea315b`, under
`code/specs/data/medical-shorthand/`. That tree is retained by this branch's
history. Its application files match every hash in `run.json` and the bundle's
software table. Replay never imports the historical model loader or calls a
model; it only checks that file's identity.

**Since 2026-12-25** the bundle in the current tree is not the recorded one: the
ADJ trust codemod rewrote its `program.adj` and re-pinned its manifest, so the
original software rejects it. Extract the recorded bundle and replay that:

```sh
git archive 12e4d47fa08c6a3c127c04b5148aedda106c444f \
  code/specs/data/medical-shorthand/evidence/synthetic-pilot-v2 \
  | tar -x -C /path/to/private-recorded
```

For a trusted checkout with that tree and the originally pinned local native
binaries, extract the original application into a separate private directory:

```sh
git archive a0047d7b63306b155924d87bee1e9463b4ea315b \
  code/specs/data/medical-shorthand | tar -x -C /path/to/private-replay
python3 /path/to/private-replay/code/specs/data/medical-shorthand/demo.py \
  --cli /path/to/original/adj-lang-cli \
  --verify /path/to/original/adj-verify \
  replay /path/to/private-recorded/code/specs/data/medical-shorthand/evidence/synthetic-pilot-v2/cases/000000/s117-000000000/bundle
```

An independently rebuilt executable with different bytes is not the pinned
binary, even if its version string matches. The recorded native identities
remain in the bundle manifest. This is strict same-implementation replay, not
a cross-platform binary-equivalence claim.

The original-code replay reproduced result, verification and explanation bytes
with zero model calls after the loader change. That establishes repeatability
of the recorded computation, not semantic validity of the extraction: this case
remains rejected and ineligible for training export.
