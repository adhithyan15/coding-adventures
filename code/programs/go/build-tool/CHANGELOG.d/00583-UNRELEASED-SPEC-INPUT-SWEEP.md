### Fixed

- An edit to only a file under `code/specs/` that a Rust crate embeds, or reads from a test or
  BUILD command, now selects that crate (#24162). This closes the known gaps listed by the
  previous entry and adds the run-time reads that sweep did not cover. Paths are under
  `code/specs/`; a trailing `/` means the whole directory.

  - `rust/adj-lang`: `data/adj-formula-stdlib/`
  - `rust/adj-lang-cli`: `data/adj-argument-ir/`, `data/adj-constraints-decompose-run/results/`, `data/adj-facts-stdlib/`, `data/adj-formula-stdlib/`, `data/adj-language-expansion/examples/`, `data/adj-stdlib-provenance/cas/`, `data/adj-stdlib-provenance/manifest.json`, `data/context-precedence/`, `data/mycin-2026/recall/anemia-edges.adj`, `data/mycin-2026/recall/anemia-recall.query.adj`, `data/mycin-2026/recall/coag-edges.adj`, `data/mycin-2026/recall/coag-recall.query.adj`, `data/mycin-2026/recall/endocrine-edges.adj`, `data/mycin-2026/recall/endocrine-recall.query.adj`, `data/mycin-2026/recall/iem-edges.adj`, `data/mycin-2026/recall/iem-recall.query.adj`, `data/mycin-2026/recall/vitamin-edges.adj`, `data/mycin-2026/recall/vitamin-recall.query.adj`, `data/papers/`
  - `rust/arc2d`: `fixtures/geometry2d-v1/cases.json`
  - `rust/barcode-layout-1d`: `fixtures/barcode-layout-1d-v1/cases.json`
  - `rust/bezier2d`: `fixtures/bezier2d-flattening-v1/cases.json`
  - `rust/canonical-cbor`: `fixtures/canonical-cbor-v1/canonical_cbor_vectors.h`
  - `rust/capability-cage`: `fixtures/capability-security-v1/taxonomy.json`
  - `rust/capability-runtime-conformance`: `VER08b-runtime-capability-conformance.md`
  - `rust/chacha20-poly1305`: `fixtures/se04-xchacha20-poly1305-v1/cases.json`
  - `rust/content_addressable_storage`: `fixtures/cas-addresses-v1/vectors.json`
  - `rust/der-asn1`: `fixtures/der-asn1-v1/cases.json`, `fixtures/der-tlv-v1/cases.json`
  - `rust/der-tlv`: `fixtures/der-tlv-v1/cases.json`
  - `rust/hw-proof`: `VER18-hardware-proofs.md`
  - `rust/ingot4-netlist`: `data/ingot4/golden/`
  - `rust/itf`: `fixtures/barcode-symbologies-v1/cases.json`
  - `rust/matrix-cpu`: `fixtures/backend-parity-v1/matrix-ir/00-dense-batch.graph.json`, `fixtures/backend-parity-v1/payloads/00-expected-output.f32le.hex`, `fixtures/backend-parity-v1/payloads/00-input-x.f32le.hex`
  - `rust/mosaic-compile`: `mosaic-compile.json`
  - `rust/mosaic-package-manifest`: `UI29-primitive-kernel.md`
  - `rust/music-machine-core`: `fixtures/music-machine/`
  - `rust/music-machine-ffi`: `fixtures/music-machine/`
  - `rust/neural-framework`: `fixtures/neural-framework-v1/checkpoints.json`, `fixtures/neural-framework-v1/dense.json`
  - `rust/nib-compiler`: `data/ingot4/golden/`
  - `rust/oauth`: `fixtures/oauth-provider-metadata-v1/cases.json`
  - `rust/programs/ingot4-golden`: `PF46-ingot-4-cpu.md`, `data/ingot4/golden/`
  - `rust/programs/ingot4-tt-package`: `data/ingot4/golden/`
  - `rust/programs/neural-fixture-consumer`: `fixtures/neural-learning-v1/labs/00-weighted-neuron.json`
  - `rust/programs/vos-link`: `VOS04-component-catalogue.md`, `VOS31-host-model-sat.md`, `vos-sched-fp-bitmap.warrant`, `vos-sched-rr.warrant`
  - `rust/programs/vos-model-sat`: `VOS30-proof-route-and-capacity.md`
  - `rust/regex-engine`: `SAFEX00-checked-pattern-language.md`, `fixtures/safex-v0/source_tokens.json`
  - `rust/required-capabilities-compiler`: `required-capabilities-compiler.json`
  - `rust/sha512`: `fixtures/sha512-v1/cases.txt`
  - `rust/smart-home-onvif-integration`: `fixtures/smart-home-onvif-origin-v1/cases.json`
  - `rust/vault-pm-format`: `fixtures/vault-pm-format-v1.hex`
  - `rust/vault-pm-storage`: `fixtures/vault-pm-storage-v1.json`
  - `rust/vos-shape-check`: `VOS03-component-shape-checker.md`
  - `rust/warrant-grammar`: `VER04w-warrant-bits.md`
  - `rust/websocket-core`: `fixtures/websocket-core-v1/cases.json`
  - `rust/x509-extension`: `fixtures/der-asn1-v1/cases.json`, `fixtures/x509-extension-v1/cases.json`
  - `rust/zip`: `fixtures/zip-raw-rfc1951-v1/cases.json`

  `rust/bezier2d` joins the existing bezier flattening consumer list in `main.go`;
  `rust/programs/vos-link`, `rust/programs/vos-model-sat` and `rust/warrant-grammar` extend
  their existing rows.

### Known gaps

- Nothing derives these rows from the sources, so a new read can still go unlisted.
- Not given a row: documents named only as strings (provenance fields, URLs), and files that
  no test or BUILD command reads (`cowsay.json` and `cows/`, `grammar-tools.json`,
  `VOS-BACKLOG.md`, and the documents only `regex-engine`'s receipts example lists).
