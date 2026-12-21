//! # A task's closed vocabulary (spec 3.2, check V5)
//!
//! A schema says which `type` words each node kind may carry, which
//! relations may link which types, and which relations are single-valued.
//! It is data, read from a schema file that the Python reference generates
//! (`pgraph/schemas/<task>.json`), so neither implementation keeps its own
//! copy:
//!
//! ```json
//! {"name": "adj110",
//!  "types": {"Fact": ["chest_pain", ...], "Quantity": ["reference_limit", "result_value"], ...},
//!  "rels": {"result_of": [["result_value", "troponin_test"], ...], ...},
//!  "functional": [["about_subject"], ["result_of"], ["limit_of"]]}
//! ```
//!
//! The checks are the Python constructor's:
//!
//! * every kind is a PG node kind, and every type word is a lowercase word;
//! * type words are distinct across kinds, so a type alone tells its kind
//!   (lowering writes the type, not the kind);
//! * `Contains` is not a schema relation (V4 checks it structurally);
//! * every relation is an IR relation, or a free lowercase word that does not
//!   collide with a lowered IR name (`same_as` would read as `SameAs`);
//! * every relation named in a functional group is in `rels`.
//!
//! Two more, from the PG-3 security review, keep V5 linear in the graph
//! whatever the schema says:
//!
//! * functional groups are non-empty and pairwise **disjoint** (so no group
//!   repeats another, and each relation belongs to at most one group); V5
//!   then counts single-valued edges in one walk over the edges, through a
//!   relation → group map, instead of one walk per group;
//! * sizes are capped, far above the real schemas:
//!
//! | cap | value | adj109 | adj110 |
//! |-----|-------|--------|--------|
//! | type words, all kinds | [`MAX_TYPE_WORDS`] = 4,096 | 16 | 62 |
//! | relations | [`MAX_RELATIONS`] = 1,024 | 4 | 8 |
//! | `(from, to)` pairs, all relations | [`MAX_RELATION_PAIRS`] = 65,536 | 54 | 381 |
//! | functional groups | [`MAX_FUNCTIONAL_GROUPS`] = 64 | 3 | 3 |
//!
//! (The file reader's own caps, 1 MiB and nesting 8, come first.)
//!
//! The file reader is strict as well: unknown or missing keys, duplicate
//! keys, duplicate words, duplicate pairs and non-strings are refused.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use coding_adventures_bounded_json::JsonValue;

use crate::json::{field, object, parse_strict};
use crate::model::{is_word, snake, Vocabulary};

/// `(from_type, to_type)`.
pub type TypePair = (String, String);

/// The most type words a schema may define, over all kinds.
pub const MAX_TYPE_WORDS: usize = 4096;
/// The most relations a schema may define.
pub const MAX_RELATIONS: usize = 1024;
/// The most `(from_type, to_type)` pairs a schema may define, over all relations.
pub const MAX_RELATION_PAIRS: usize = 65536;
/// The most functional (single-valued) groups a schema may define.
pub const MAX_FUNCTIONAL_GROUPS: usize = 64;

/// A task schema. Build it with [`Schema::new`] or [`Schema::from_json`];
/// both run every check, so a `Schema` value is always well-formed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schema {
    name: String,
    types: BTreeMap<String, BTreeSet<String>>,
    rels: BTreeMap<String, BTreeSet<TypePair>>,
    functional: Vec<BTreeSet<String>>,
    /// Relation → the index of its functional group (groups are disjoint).
    /// Derived from `functional`, so it never makes two equal schemas differ.
    group_of: BTreeMap<String, usize>,
}

/// Why a schema was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaError(pub String);

impl fmt::Display for SchemaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "schema: {}", self.0)
    }
}

impl std::error::Error for SchemaError {}

fn err<T>(msg: impl Into<String>) -> Result<T, SchemaError> {
    Err(SchemaError(msg.into()))
}

impl Schema {
    /// A checked schema.
    pub fn new(
        name: impl Into<String>,
        types: BTreeMap<String, BTreeSet<String>>,
        rels: BTreeMap<String, BTreeSet<TypePair>>,
        functional: Vec<BTreeSet<String>>,
    ) -> Result<Schema, SchemaError> {
        let name = name.into();
        if !is_word(&name) {
            return err(format!("schema name {name:?} is not a lowercase word"));
        }
        let words: usize = types.values().map(BTreeSet::len).sum();
        let pairs: usize = rels.values().map(BTreeSet::len).sum();
        for (what, n, cap) in [
            ("type words", words, MAX_TYPE_WORDS),
            ("relations", rels.len(), MAX_RELATIONS),
            ("relation pairs", pairs, MAX_RELATION_PAIRS),
            ("functional groups", functional.len(), MAX_FUNCTIONAL_GROUPS),
        ] {
            if n > cap {
                return err(format!("{name}: {n} {what}; at most {cap} are allowed"));
            }
        }
        let vocab = Vocabulary::get();
        let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
        for (kind, words) in &types {
            if vocab.kind(kind).is_none() {
                return err(format!("{name}: unknown kind {kind}"));
            }
            for w in words {
                if !is_word(w) {
                    return err(format!("{name}: type {w:?} is not a lowercase word"));
                }
                if let Some(other) = seen.insert(w, kind) {
                    return err(format!(
                        "{name}: type {w} is used by both {other} and {kind}"
                    ));
                }
            }
        }
        let lowered_ir: Vec<String> = vocab.relations.iter().map(|(n, _)| snake(n)).collect();
        for rel in rels.keys() {
            if rel == "Contains" {
                return err(format!(
                    "{name}: Contains is structural (V4), not a schema relation"
                ));
            }
            if !vocab.is_ir_relation(rel) && (!is_word(rel) || lowered_ir.contains(rel)) {
                return err(format!(
                    "{name}: relation {rel:?} is neither an IR relation nor a free word"
                ));
            }
        }
        let mut group_of: BTreeMap<String, usize> = BTreeMap::new();
        for (i, group) in functional.iter().enumerate() {
            if group.is_empty() {
                return err(format!("{name}: functional group {i} is empty"));
            }
            for rel in group {
                if !rels.contains_key(rel) {
                    return err(format!("{name}: functional relation {rel} is not in rels"));
                }
                if let Some(j) = group_of.insert(rel.clone(), i) {
                    return err(format!(
                        "{name}: functional relation {rel} is in groups {j} and {i}; groups must be disjoint"
                    ));
                }
            }
        }
        Ok(Schema {
            name,
            types,
            rels,
            functional,
            group_of,
        })
    }

    /// Read a schema file (Python: `Schema.from_json`).
    pub fn from_json(raw: &[u8]) -> Result<Schema, SchemaError> {
        // A schema file is small and shallow; these caps only stop a runaway.
        let top =
            parse_strict(raw, 1 << 20, 8).map_err(|e| SchemaError(format!("schema file: {e}")))?;
        let m = object(&top, &["name", "types", "rels", "functional"], &[], || {
            "schema file".into()
        })
        .map_err(SchemaError)?;
        let get = |k| field(m, k).expect("object() checked the key set");
        let (
            JsonValue::String(name),
            JsonValue::Object(types_in),
            JsonValue::Object(rels_in),
            JsonValue::Array(groups),
        ) = (get("name"), get("types"), get("rels"), get("functional"))
        else {
            return err(
                "schema file: name is a string, types and rels are objects, functional is a list",
            );
        };
        let mut types = BTreeMap::new();
        for (kind, words) in types_in {
            types.insert(
                kind.clone(),
                distinct_strings(words, &format!("types[{kind}]"))?,
            );
        }
        let mut rels = BTreeMap::new();
        for (rel, pairs) in rels_in {
            let JsonValue::Array(pairs) = pairs else {
                return err(format!("schema file: rels[{rel}] must be a list of pairs"));
            };
            let mut set = BTreeSet::new();
            for p in pairs {
                let pair = match p {
                    JsonValue::Array(two) => match two.as_slice() {
                        [JsonValue::String(a), JsonValue::String(b)] => (a.clone(), b.clone()),
                        _ => {
                            return err(format!(
                            "schema file: rels[{rel}] must be distinct [from_type, to_type] pairs"
                        ))
                        }
                    },
                    _ => {
                        return err(format!(
                            "schema file: rels[{rel}] must be distinct [from_type, to_type] pairs"
                        ))
                    }
                };
                if !set.insert(pair) {
                    return err(format!(
                        "schema file: rels[{rel}] must be distinct [from_type, to_type] pairs"
                    ));
                }
            }
            rels.insert(rel.clone(), set);
        }
        let functional = groups
            .iter()
            .map(|g| distinct_strings(g, "a functional group"))
            .collect::<Result<Vec<_>, _>>()?;
        Schema::new(name.clone(), types, rels, functional)
    }

    /// The schema's name (`adj109`, `adj110`, ...).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// May a node of `kind` carry type `ty`?
    pub fn allows_type(&self, kind: &str, ty: &str) -> bool {
        self.types.get(kind).is_some_and(|words| words.contains(ty))
    }

    /// The allowed `(from_type, to_type)` pairs of a relation, if it is in the schema.
    pub fn relation_pairs(&self, rel: &str) -> Option<&BTreeSet<TypePair>> {
        self.rels.get(rel)
    }

    /// The single-valued groups of relations.
    pub fn functional(&self) -> &[BTreeSet<String>] {
        &self.functional
    }

    /// The index in [`Schema::functional`] of the one group holding `rel`.
    pub fn functional_group(&self, rel: &str) -> Option<usize> {
        self.group_of.get(rel).copied()
    }

    /// The kind whose vocabulary holds `ty`.
    pub fn kind_of(&self, ty: &str) -> Option<&str> {
        self.types
            .iter()
            .find(|(_, words)| words.contains(ty))
            .map(|(k, _)| k.as_str())
    }
}

fn distinct_strings(v: &JsonValue, what: &str) -> Result<BTreeSet<String>, SchemaError> {
    let bad = || {
        SchemaError(format!(
            "schema file: {what} must be a list of distinct strings"
        ))
    };
    let JsonValue::Array(items) = v else {
        return Err(bad());
    };
    let mut set = BTreeSet::new();
    for item in items {
        let JsonValue::String(s) = item else {
            return Err(bad());
        };
        if !set.insert(s.clone()) {
            return Err(bad());
        }
    }
    Ok(set)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(words: &[&str]) -> BTreeSet<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    fn try_new(
        types: &[(&str, &[&str])],
        rels: &[&str],
        functional: &[&[&str]],
    ) -> Result<Schema, SchemaError> {
        Schema::new(
            "t",
            types.iter().map(|(k, w)| (k.to_string(), set(w))).collect(),
            rels.iter()
                .map(|r| (r.to_string(), BTreeSet::new()))
                .collect(),
            functional.iter().map(|g| set(g)).collect(),
        )
    }

    #[test]
    fn constructor_checks() {
        assert!(try_new(&[("Fact", &["a"])], &["r", "SameAs"], &[&["r"]]).is_ok());
        for (types, rels, functional) in [
            (vec![("Phrase", &["a"][..])], vec![], vec![]),
            (vec![("Fact", &["A"][..])], vec![], vec![]),
            (
                vec![("Fact", &["a"][..]), ("Entity", &["a"][..])],
                vec![],
                vec![],
            ),
            (vec![], vec!["Contains"], vec![]),
            (vec![], vec!["same_as"], vec![]),
            (vec![], vec!["Bogus"], vec![]),
            (vec![], vec!["r"], vec![&["q"][..]]),
            // Functional groups: empty, repeated, overlapping (PG-3 security review).
            (vec![], vec!["r"], vec![&[][..]]),
            (vec![], vec!["r"], vec![&["r"][..], &["r"][..]]),
            (vec![], vec!["r", "s"], vec![&["r", "s"][..], &["s"][..]]),
        ] {
            assert!(
                try_new(&types, &rels, &functional).is_err(),
                "{types:?} {rels:?} {functional:?}"
            );
        }
    }

    /// Each cap admits exactly its limit and refuses one more.
    #[test]
    fn sizes_are_capped() {
        let words = |n: usize| -> BTreeSet<String> { (0..n).map(|i| format!("w{i}")).collect() };
        let rels = |n: usize, pairs: usize| -> BTreeMap<String, BTreeSet<TypePair>> {
            (0..n)
                .map(|i| {
                    let p = (0..pairs)
                        .map(|j| (format!("a{j}"), format!("b{i}")))
                        .collect();
                    (format!("r{i}"), p)
                })
                .collect()
        };
        let groups = |n: usize| -> Vec<BTreeSet<String>> {
            (0..n)
                .map(|i| [format!("r{i}")].into_iter().collect())
                .collect()
        };
        let make = |w, r, p, g| {
            Schema::new(
                "t",
                [("Fact".to_string(), words(w))].into(),
                rels(r, p),
                groups(g),
            )
        };
        assert!(make(MAX_TYPE_WORDS, 1, 1, 0).is_ok());
        assert!(make(MAX_TYPE_WORDS + 1, 1, 1, 0).is_err());
        assert!(make(1, MAX_RELATIONS, 1, 0).is_ok());
        assert!(make(1, MAX_RELATIONS + 1, 1, 0).is_err());
        assert!(make(1, 64, MAX_RELATION_PAIRS / 64, 0).is_ok());
        assert!(make(1, 64, MAX_RELATION_PAIRS / 64 + 1, 0).is_err());
        assert!(make(1, MAX_FUNCTIONAL_GROUPS, 1, MAX_FUNCTIONAL_GROUPS).is_ok());
        let e = make(1, MAX_FUNCTIONAL_GROUPS + 1, 1, MAX_FUNCTIONAL_GROUPS + 1).unwrap_err();
        assert_eq!(e.0, "t: 65 functional groups; at most 64 are allowed");
    }

    #[test]
    fn from_json_reads_the_generated_files() {
        let s = Schema::from_json(br#"{"name":"x","types":{"Fact":["a","b"],"Entity":["p"]},
            "rels":{"r":[["a","p"],["b","p"]],"After":[["a","a"]],"Before":[]},"functional":[["r"],["After","Before"]]}"#)
        .unwrap();
        assert_eq!(s.name(), "x");
        assert!(
            s.allows_type("Fact", "b")
                && !s.allows_type("Fact", "p")
                && !s.allows_type("Quantity", "a")
        );
        assert!(s
            .relation_pairs("r")
            .unwrap()
            .contains(&("a".into(), "p".into())));
        assert!(s.relation_pairs("q").is_none());
        assert_eq!(s.functional().len(), 2);
        assert_eq!(
            (
                s.functional_group("r"),
                s.functional_group("Before"),
                s.functional_group("q")
            ),
            (Some(0), Some(1), None)
        );
        assert_eq!(s.kind_of("p"), Some("Entity"));
        assert_eq!(s.kind_of("z"), None);
    }

    #[test]
    fn from_json_is_strict() {
        // The same list as the Python test test_schema_from_json_is_strict.
        let bad: [&str; 19] = [
            "[]",
            r#"{"name":"x"}"#,
            r#"{"name":"x","types":{},"rels":{},"functional":[],"extra":1}"#,
            r#"{"name":"x","name":"y","types":{},"rels":{},"functional":[]}"#,
            r#"{"name":1,"types":{},"rels":{},"functional":[]}"#,
            r#"{"name":"X-1","types":{},"rels":{},"functional":[]}"#,
            r#"{"name":"x","types":[],"rels":{},"functional":[]}"#,
            r#"{"name":"x","types":{"Fact":["a","a"]},"rels":{},"functional":[]}"#,
            r#"{"name":"x","types":{"Fact":[1]},"rels":{},"functional":[]}"#,
            r#"{"name":"x","types":{"Fact":["a"]},"rels":{"r":{}},"functional":[]}"#,
            r#"{"name":"x","types":{"Fact":["a"]},"rels":{"r":[["a"]]},"functional":[]}"#,
            r#"{"name":"x","types":{"Fact":["a"]},"rels":{"r":[["a","a"],["a","a"]]},"functional":[]}"#,
            r#"{"name":"x","types":{"Fact":["a"]},"rels":{"r":[["a",1]]},"functional":[]}"#,
            r#"{"name":"x","types":{"Fact":["a"]},"rels":{"r":["ab"]},"functional":[]}"#,
            r#"{"name":"x","types":{"Fact":["a"]},"rels":{},"functional":[["r"]]}"#,
            r#"{"name":"x","types":{"Fact":["a"]},"rels":{},"functional":[["r","r"]]}"#,
            r#"{"name":"x","types":{"Fact":["a"]},"rels":{"Contains":[]},"functional":[]}"#,
            r#"{"name":"x","types":{"Phrase":["a"]},"rels":{},"functional":[]}"#,
            r#"{"name":"x","types":{"Fact":["a"]},"rels":{},"functional":[1.5]}"#,
        ];
        for text in bad {
            assert!(Schema::from_json(text.as_bytes()).is_err(), "{text}");
        }
        let empty = Schema::from_json(
            br#"{"name":"x","types":{"Fact":["a"]},"rels":{"r":[]},"functional":[]}"#,
        );
        assert!(empty.unwrap().relation_pairs("r").unwrap().is_empty());
        assert!(
            Schema::from_json(br#"{"name":"x","types":{},"rels":{},"functional":["r"]}"#).is_err()
        );
        assert!(Schema::from_json(b"\xff")
            .unwrap_err()
            .to_string()
            .starts_with("schema: schema file"));
    }
}
