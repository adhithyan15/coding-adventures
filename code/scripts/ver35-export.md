# Data-only codec export correspondence

`ver35_export.check_codec_export` implements the closed
[VER35e profile](../specs/VER35e-data-only-codec-export.md). It accepts the
root-relative payload mapping from `release_gate.inspect_artifact`, a complete
independently admitted source byte mapping, and trusted expected revision and
version. Success returns `None`; unsupported or mismatched data raises a fixed
`ExportError`. There is no host operation or candidate execution in this helper.

It requires all thirteen selected files, including ASSURANCE.md, plus precisely
the three Cargo-generated entries. It checks selected bytes, source/normalized
manifest correspondence, the dependency-free lock and exact VCS identity.
Unknown hooks, targets, features, dependencies and fields fail closed. Metadata
is bounded before TOML/JSON parsing, duplicate JSON keys are refused, and typed
comparison distinguishes boolean false from integer zero.

The caller must establish authentic immutable source admission and retain the
bounded archive reader's compressed identity. A candidate's matching copy is
insufficient. The helper does not authenticate reports, reproduce compressed
Cargo bytes, validate behavior, certify capabilities or approve publication.
F13 remains unavailable. It is not yet integrated into publish.yml: #21183
still needs the separate candidate/authority handoff and safe publisher boundary;
#21189 owns first-instruction runtime isolation. No issue is closed by this
correspondence helper alone.

Run the harmless mutation controls from the repository root:

VER35ap adds the separate `check_core_alloc_export` entry point. Its fixed
fourteen-source/seventeen-archive closure includes src/capabilities.rs and
requires exact rust-version 1.85. The legacy entry point remains thirteen
sources without that metadata. Trusted application context chooses the entry
point; no candidate field can select or expand the profile. Correspondence
does not establish canonical generation, compiler linking or capability truth.

```sh
python3 -m unittest discover -s code/scripts/tests -p test_ver35_export.py
```
