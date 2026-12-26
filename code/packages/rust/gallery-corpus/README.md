# gallery-corpus

IC19: the fixture corpus of the Toy Gallery. Part of the Toy Gallery dogfood app for Venture's image
codecs.

The committed reference fixtures and everything needed to read them safely:
the manifest, the 72-cell JPEG matrix, the GIF cases, the source pictures, a
GIF assembler for hostile-input tests, and `ByteStore`, the narrow trait all
reads go through. The library touches no file system.

It also serves the nightly lane's real files: `structure::inspect` says what a
JPEG, GIF or PNG is made of from its headers, and `archive` reads zip files and
byte ranges of large zips within limits.

## Usage

```rust
use gallery_corpus::{Manifest, ManifestLimits, MemoryStore};

let mut store = MemoryStore::new();
store.insert("manifest.tsv", Vec::new());
let manifest = Manifest::load(&store, "manifest.tsv", &ManifestLimits::default());
```

`fixtures/README.md` records which independent tool wrote and read every file.

## Contracts

- Warrant: [`code/specs/gallery-corpus.warrant`](../../../specs/gallery-corpus.warrant) (parsed and
  type-checked; no evidence bindings).
- CWE declaration: [`code/specs/gallery-corpus.hardening.json`](../../../specs/gallery-corpus.hardening.json);
  each discharged row has a `cwe_<id>_` test in `tests/`.
- Specification: [IC19](../../../specs/IC19-toy-gallery-dogfood.md).
