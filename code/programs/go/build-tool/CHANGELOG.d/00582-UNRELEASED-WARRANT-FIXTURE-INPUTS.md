### Fixed

- An edit to only a file under `code/specs/` that a Rust crate embeds with `include_str!` now
  selects that crate (#24117), for these ten:
  - `warrant-grammar`: all of `code/specs/fixtures/warrant-profile-machine-check-v1/`, also
    added to the trees hashed for the package;
  - `warrant-machine`: `pos-refines-two-clock.warrant` in that directory;
  - `ingot4-isa` and `cpu-lockstep`: `code/specs/data/ingot4/golden/`;
  - `warrant-corpus-gen`: eight specifications and fixtures its tests embed;
  - `warrant-ir`: `code/specs/hash-functions.warrant`;
  - `twig-type-checker`: two Warrant documents;
  - `test-bootstrap`: the `fuzz-v1` and `pbt-v1` corpora;
  - `programs/vos-link` and `programs/vos-model-sat`: the hardware-profile refusal document.

### Known gaps

- Found by the same sweep and not yet fixed: an edit to only the file named does not select
  the crate. Paths below are under `code/specs/`; source lines are under `code/packages/rust/`
  (`programs/` means `code/programs/rust/`).

  | Source | Embedded file |
  |---|---|
  | `adj-lang/src/lower.rs:4703` | `data/adj-formula-stdlib/clinical/bmi.adj` |
  | `arc2d/src/lib.rs:636` | `fixtures/geometry2d-v1/cases.json` |
  | `bezier2d/src/lib.rs:923` | `fixtures/bezier2d-flattening-v1/cases.json` |
  | `canonical-cbor/tests/portable_conformance.rs:6` | `fixtures/canonical-cbor-v1/canonical_cbor_vectors.h` |
  | `capability-cage/src/category.rs:304` | `fixtures/capability-security-v1/taxonomy.json` |
  | `matrix-cpu/tests/backend_parity_fixture.rs:7,11,12` | three files under `fixtures/backend-parity-v1/` |
  | `mosaic-compile/src/main.rs:1994` | `mosaic-compile.json` |
  | `mosaic-package-manifest/src/schema.rs:238` | `UI29-primitive-kernel.md` |
  | `neural-framework/tests/dense.rs:19,103` | `fixtures/neural-framework-v1/{checkpoints,dense}.json` |
  | `programs/neural-fixture-consumer/src/main.rs:217` | `fixtures/neural-learning-v1/labs/00-weighted-neuron.json` |
  | `oauth/tests/provider_metadata_conformance.rs:11` | `fixtures/oauth-provider-metadata-v1/cases.json` |
  | `regex-engine/tests/safex_language_conformance.rs:20` | `SAFEX00-checked-pattern-language.md` |
  | `regex-engine/tests/safex_source_language.rs:20` | `fixtures/safex-v0/source_tokens.json` |
  | `smart-home-onvif-integration/tests/origin_policy.rs:15` | `fixtures/smart-home-onvif-origin-v1/cases.json` |
  | `vault-pm-format/src/lib.rs:1373` | `fixtures/vault-pm-format-v1.hex` |
  | `vault-pm-storage/src/lib.rs:42` | `fixtures/vault-pm-storage-v1.json` |
  | `websocket-core/tests/portable_conformance.rs:8` | `fixtures/websocket-core-v1/cases.json` |

  The sweep covered `include_str!` and `include_bytes!` only, not files read at run time.
