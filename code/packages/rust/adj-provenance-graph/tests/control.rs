//! # The negative control: a build that skips check V5
//!
//! The PG-3 cross-check (`pgraph/pg3_crosscheck.py`) shows that the Rust and
//! Python verifiers agree. Agreement only means something if the harness can
//! *see* a disagreement, so it also runs a deliberately broken build:
//!
//! ```text
//!   cargo build --release --features control-skip-v5
//! ```
//!
//! which never reports V5 (vocabulary and schema). The cross-check must find
//! disagreements against that build, or the comparison is blind.
//!
//! This file runs in both builds and pins the difference: the same graphs
//! fail V5 in the default build and pass in the control build.
//!
//! ```text
//!   cargo test -p adj-provenance-graph --test control
//!   cargo test -p adj-provenance-graph --features control-skip-v5 --test control
//! ```
//!
//! (The other integration tests expect V5, so the feature build skips them.)

use adj_provenance_graph::values::DefaultReader;
use adj_provenance_graph::{verify, Limits, Schema};

const DOC: &[u8] = b"Troponin 0.05 ng/mL.";

const SCHEMA: &str = r#"{"name":"control","types":{"Document":["document"],"Sentence":["sentence"],
"Fact":["troponin_test"],"Quantity":["result_value"]},
"rels":{"result_of":[["result_value","troponin_test"]]},"functional":[["result_of"]]}"#;

/// A canonical graph over `DOC` whose Fact has type `fact_type`.
fn graph(fact_type: &str) -> Vec<u8> {
    let sha = coding_adventures_sha256::sha256_hex(DOC);
    format!(
        concat!(
            r#"{{"doc_len":20,"doc_sha256":"{sha}","edges":["#,
            r#"{{"cue_spans":[],"from":"n0","id":"e0","modality":"Present","origin":"structural","polarity":"Affirmed","rel":"Contains","to":"n1"}},"#,
            r#"{{"cue_spans":[],"from":"n1","id":"e1","modality":"Present","origin":"structural","polarity":"Affirmed","rel":"Contains","to":"n2"}},"#,
            r#"{{"cue_spans":[],"from":"n1","id":"e2","modality":"Present","origin":"structural","polarity":"Affirmed","rel":"Contains","to":"n3"}},"#,
            r#"{{"cue_spans":[[0,8]],"from":"n3","id":"e3","modality":"Present","origin":"extracted","polarity":"Affirmed","rel":"result_of","to":"n2"}}],"nodes":["#,
            r#"{{"id":"n0","kind":"Document","modality":"Present","origin":"structural","polarity":"Affirmed","spans":[],"type":"document"}},"#,
            r#"{{"id":"n2","kind":"Fact","modality":"Present","origin":"extracted","polarity":"Affirmed","spans":[[0,8]],"type":"{ty}"}},"#,
            r#"{{"id":"n1","kind":"Sentence","modality":"Present","origin":"structural","polarity":"Affirmed","spans":[[0,20]],"type":"sentence"}},"#,
            r#"{{"id":"n3","kind":"Quantity","modality":"Present","origin":"extracted","polarity":"Affirmed","spans":[[9,19]],"type":"result_value","value":{{"mag":"0.05","t":"quantity","unit":"ng_per_ml"}}}}],"pg":1}}"#
        ),
        sha = sha,
        ty = fact_type
    )
    .into_bytes()
}

fn codes(fact_type: &str) -> Vec<&'static str> {
    let schema = Schema::from_json(SCHEMA.as_bytes()).unwrap();
    let r = verify(
        &graph(fact_type),
        DOC,
        &schema,
        &Limits::default(),
        &DefaultReader,
    );
    r.checks_failed().iter().map(|c| c.code()).collect()
}

#[test]
fn both_builds_pass_a_valid_graph() {
    assert_eq!(codes("troponin_test"), Vec::<&str>::new());
}

#[test]
fn only_the_control_build_misses_vocabulary_failures() {
    let expected: &[&str] = if cfg!(feature = "control-skip-v5") {
        &[]
    } else {
        &["V5"]
    };
    assert_eq!(codes("myocarditis"), expected); // not in the schema
    assert_eq!(codes("Troponin"), expected); // not even a word
}
