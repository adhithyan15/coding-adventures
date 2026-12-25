//! # adj-provenance-graph: byte-provenance graphs (ADJ-PROVENANCE-GRAPH, PG-3)
//!
//! A **provenance graph** (PG) is a graph over one document's bytes. Each node
//! is a mention, a value, a sentence or (PG-1.1) a section, one field of a
//! multi-field document; each edge is a relation between them.
//! Every node and edge points back into the document by byte offsets, so
//! every step of an answer can cite the bytes it came from.
//!
//! ```text
//!   doc:  "Troponin was 0.04 ng/mL (ref < 0.03 ng/mL)."
//!
//!   n0 Document
//!    └─Contains─▶ n1 Sentence [0, 43)
//!                  ├─Contains─▶ n2 Fact troponin_test [0, 8)
//!                  ├─Contains─▶ n3 Quantity result_value [13, 23)    = quantity(0.04, ng_per_ml)
//!                  └─Contains─▶ n4 Quantity reference_limit [31, 41) = quantity(0.03, ng_per_ml)
//!   n3 ──result_of──▶ n2   (cue "was")
//!   n4 ──limit_of───▶ n3   (cue "ref <")
//! ```
//!
//! A document of several fields (a VAERS report's narrative, lab data,
//! history and current illness, each under a header line) adds one level,
//! `Document → Section → Sentence → mention`. A Section's span is its field's
//! bytes; the header lines belong to no node (PG-1.1).
//!
//! This crate is the **primary implementation** (PG-3). The Python reference
//! in ADJ110's `pgraph/` defines the semantics and stays as the independent
//! second implementation; a cross-check on a generated corpus of valid and
//! invalid graphs requires both to agree exactly on the failure codes, the
//! canonical bytes, the lowered facts and the comparison facts.
//!
//! ## The pipeline
//!
//! ```text
//!   PG-JSON bytes ──json::read──▶ Graph ──verify (V0..V10)──▶ Verified ──┬─ lower   ──▶ node/value/edge facts
//!        ▲                                                               └─ compare ──▶ cmp facts
//!        └──────────────── json::write (canonical; V10 compares) ───────┘
//! ```
//!
//! | module      | what it holds |
//! |-------------|---------------|
//! | [`model`]   | `Node`, `Edge`, `Graph`, `Value`, `Limits`, and the vocabulary taken from `adjudication-ir` |
//! | [`schema`]  | a task's closed vocabulary, read from a schema file |
//! | [`json`]    | the canonical writer and the strict reader (V8 limits before parsing) |
//! | [`values`]  | the deterministic value reader that V7 re-runs |
//! | [`verify`](mod@verify) | checks V0 to V10; the only maker of [`verify::Verified`] |
//! | [`lower`]   | Adj-Lang `node/6`, `value/3` and `edge/6` facts |
//! | [`compare`] | `cmp/4` facts by exact decimal comparison |
//! | [`batch`]   | the `pgraph batch` line protocol and JSON reports (pure; the binary does the I/O) |
//!
//! ## No host authority
//!
//! The library takes bytes and returns values. It never opens a file, reads
//! the clock, the environment or a stream (CLAUDE.md 16 and 17). The `pgraph`
//! executable in `src/bin/pgraph.rs` is the application boundary that reads
//! named files and stdin and writes stdout.
//!
//! ```
//! use adj_provenance_graph::{json, lower, schema::Schema, values::DefaultReader, verify, Limits};
//!
//! let doc = b"Patient was hospitalised.";
//! let schema = Schema::from_json(br#"{"name":"demo","types":{"Document":["document"],
//!     "Sentence":["sentence"],"Fact":["hospitalised"]},"rels":{},"functional":[]}"#).unwrap();
//! let sha = coding_adventures_sha256::sha256_hex(doc);
//! let raw = format!(concat!(
//!     r#"{{"doc_len":25,"doc_sha256":"{}","edges":["#,
//!     r#"{{"cue_spans":[],"from":"n0","id":"e0","modality":"Present","origin":"structural","polarity":"Affirmed","rel":"Contains","to":"n1"}},"#,
//!     r#"{{"cue_spans":[],"from":"n1","id":"e1","modality":"Present","origin":"structural","polarity":"Affirmed","rel":"Contains","to":"n2"}}],"#,
//!     r#""nodes":[{{"id":"n0","kind":"Document","modality":"Present","origin":"structural","polarity":"Affirmed","spans":[],"type":"document"}},"#,
//!     r#"{{"id":"n1","kind":"Sentence","modality":"Present","origin":"structural","polarity":"Affirmed","spans":[[0,25]],"type":"sentence"}},"#,
//!     r#"{{"id":"n2","kind":"Fact","modality":"Present","origin":"extracted","polarity":"Affirmed","spans":[[12,24]],"type":"hospitalised"}}],"pg":1}}"#),
//!     sha);
//! let report = verify::verify(raw.as_bytes(), doc, &schema, &Limits::default(), &DefaultReader);
//! let verified = report.verified.expect("the graph passes V0 to V10");
//! assert_eq!(verified.canonical(), raw.as_bytes());
//! assert_eq!(lower::lower(&verified, "c0").unwrap()[2],
//!            "relate node(c0, n2, hospitalised, affirmed, present, extracted)");
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod batch;
pub mod compare;
pub mod json;
pub mod lower;
pub mod model;
pub mod schema;
pub mod values;
pub mod verify;

pub use model::{Edge, Graph, Limits, Node, Span, Value};
pub use schema::Schema;
pub use verify::{verify, Check, Failure, Report, Verified};
