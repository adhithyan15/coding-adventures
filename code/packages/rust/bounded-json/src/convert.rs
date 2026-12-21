//! Schema-driven conversion between Rust types and [`JsonValue`](crate::JsonValue).
//!
//! This is the Phase-0 middle path for dropping `serde`: hand-written
//! [`JsonConvert`] impls for odd shapes, plus three `macro_rules!`
//! schema macros ([`impl_json_struct`], [`impl_json_enum`],
//! [`impl_json_tagged_enum`]) covering the common derive subset
//! (structs with req/opt/default/skip fields, unit enums, and
//! serde-internal-tag-layout enums). Wire names are explicit string
//! literals — grep-able bytes, more warrant-friendly than `rename_all`
//! magic. Zero dependencies.
//!
//! Parity notes (serde-compatible defaults): unknown object members
//! are ignored on read; duplicate wire names collapse last-wins (via
//! [`JsonValue::remove`](crate::JsonValue::remove)); integers read
//! from integer spellings only (a float spelling is an error, as in
//! `serde_json`); integer spellings widen to floats.

use crate::{JsonNumber, JsonValue};
use std::fmt::{self, Display, Formatter};

/// Conversion failure with the JSON path of the offending value.
///
/// Paths join object keys with `.` and index arrays as `[i]`, so a
/// failure three levels deep reads `doc.items.[2].id`. Empty path
/// means the root value itself was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConvertError {
    /// JSON path of the offending value ("" for the root).
    pub path: String,
    /// Human-readable cause (expected-vs-got).
    pub msg: String,
}

impl ConvertError {
    /// Build a root-relative error. Public because schema-macro
    /// expansions in downstream crates call it.
    pub fn at(path: impl Into<String>, msg: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            msg: msg.into(),
        }
    }

    /// Prefix this error's path with one field or index step.
    /// Public because schema-macro expansions call it.
    pub fn field(self, step: &str) -> Self {
        Self {
            path: if self.path.is_empty() {
                step.to_string()
            } else {
                format!("{step}.{}", self.path)
            },
            msg: self.msg,
        }
    }
}

impl Display for ConvertError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            write!(formatter, "json convert: {}", self.msg)
        } else {
            write!(formatter, "json convert at {}: {}", self.path, self.msg)
        }
    }
}

impl std::error::Error for ConvertError {}

/// Two-way conversion between a Rust type and [`JsonValue`].
///
/// The hand-written escape hatch next to the schema macros: implement
/// this directly for shapes the macros don't cover (untagged enums,
/// flattened fields, custom formats). Macro-generated impls delegate
/// nested fields here, so hand-written and macro types compose.
pub trait JsonConvert: Sized {
    /// Convert to a JSON value. Total: every `Self` has a form
    /// (non-finite floats stay representable and fail closed later,
    /// at emit time).
    fn to_value(&self) -> JsonValue;

    /// Convert from a JSON value, rejecting mismatches with a
    /// path-carrying error.
    fn from_value(value: JsonValue) -> Result<Self, ConvertError>;
}

impl JsonConvert for JsonValue {
    fn to_value(&self) -> JsonValue {
        self.clone()
    }

    fn from_value(value: JsonValue) -> Result<Self, ConvertError> {
        Ok(value)
    }
}

impl JsonConvert for JsonNumber {
    fn to_value(&self) -> JsonValue {
        JsonValue::Number(self.clone())
    }

    fn from_value(value: JsonValue) -> Result<Self, ConvertError> {
        match value {
            JsonValue::Number(number) => Ok(number),
            other => Err(ConvertError::at(
                "",
                format!("expected number, got {}", kind_of(&other)),
            )),
        }
    }
}

/// Short kind name for expected-vs-got messages (avoids dumping
/// whole values into errors).
fn kind_of(value: &JsonValue) -> &'static str {
    match value {
        JsonValue::Object(_) => "object",
        JsonValue::Array(_) => "array",
        JsonValue::String(_) => "string",
        JsonValue::Number(_) => "number",
        JsonValue::Bool(_) => "bool",
        JsonValue::Null => "null",
    }
}

impl JsonConvert for String {
    fn to_value(&self) -> JsonValue {
        JsonValue::from(self.clone())
    }

    fn from_value(value: JsonValue) -> Result<Self, ConvertError> {
        match value {
            JsonValue::String(text) => Ok(text),
            other => Err(ConvertError::at(
                "",
                format!("expected string, got {}", kind_of(&other)),
            )),
        }
    }
}

impl JsonConvert for bool {
    fn to_value(&self) -> JsonValue {
        JsonValue::from(*self)
    }

    fn from_value(value: JsonValue) -> Result<Self, ConvertError> {
        match value {
            JsonValue::Bool(flag) => Ok(flag),
            other => Err(ConvertError::at(
                "",
                format!("expected bool, got {}", kind_of(&other)),
            )),
        }
    }
}

/// Integer impls over integer spellings only. Conversion into the
/// target goes through `TryFrom` from whichever arm holds the value,
/// so out-of-range (including negative-into-unsigned and
/// past-`i64::MAX`-into-signed) is an error, never a wrap.
macro_rules! impl_json_int {
    ($($ty:ty),*) => {
        $(
            impl JsonConvert for $ty {
                fn to_value(&self) -> JsonValue {
                    JsonValue::from(*self)
                }

                fn from_value(value: JsonValue) -> Result<Self, ConvertError> {
                    match value {
                        JsonValue::Number(JsonNumber::Integer(raw)) => {
                            <$ty>::try_from(raw).map_err(|_| {
                                ConvertError::at(
                                    "",
                                    format!(
                                        "integer {} out of range for {}",
                                        raw,
                                        stringify!($ty)
                                    ),
                                )
                            })
                        }
                        JsonValue::Number(JsonNumber::UInteger(raw)) => {
                            <$ty>::try_from(raw).map_err(|_| {
                                ConvertError::at(
                                    "",
                                    format!(
                                        "integer {} out of range for {}",
                                        raw,
                                        stringify!($ty)
                                    ),
                                )
                            })
                        }
                        other => Err(ConvertError::at(
                            "",
                            format!(
                                "expected {}, got {}",
                                stringify!($ty),
                                kind_of(&other)
                            ),
                        )),
                    }
                }
            }
        )*
    };
}

impl_json_int!(i64, i32, i16, i8, u64, u32, u16, u8, usize);

impl JsonConvert for f64 {
    fn to_value(&self) -> JsonValue {
        JsonValue::from(*self)
    }

    fn from_value(value: JsonValue) -> Result<Self, ConvertError> {
        match value {
            // Integers widen (serde parity). Past 2^53 the result is
            // the nearest f64 — same rounding `serde_json` performs.
            JsonValue::Number(JsonNumber::Integer(raw)) => Ok(raw as f64),
            JsonValue::Number(JsonNumber::UInteger(raw)) => Ok(raw as f64),
            JsonValue::Number(JsonNumber::Float(raw)) => Ok(raw),
            other => Err(ConvertError::at(
                "",
                format!("expected f64, got {}", kind_of(&other)),
            )),
        }
    }
}

impl JsonConvert for f32 {
    fn to_value(&self) -> JsonValue {
        JsonValue::from(*self)
    }

    fn from_value(value: JsonValue) -> Result<Self, ConvertError> {
        f64::from_value(value).map(|wide| wide as f32)
    }
}

impl<T: JsonConvert> JsonConvert for Option<T> {
    fn to_value(&self) -> JsonValue {
        match self {
            Some(inner) => inner.to_value(),
            None => JsonValue::Null,
        }
    }

    fn from_value(value: JsonValue) -> Result<Self, ConvertError> {
        match value {
            // Explicit null reads as None (serde parity); a missing
            // field never reaches here — the struct macro maps
            // absence to None itself.
            JsonValue::Null => Ok(None),
            other => Ok(Some(T::from_value(other)?)),
        }
    }
}

impl<T: JsonConvert> JsonConvert for Vec<T> {
    fn to_value(&self) -> JsonValue {
        JsonValue::Array(self.iter().map(JsonConvert::to_value).collect())
    }

    fn from_value(value: JsonValue) -> Result<Self, ConvertError> {
        match value {
            JsonValue::Array(items) => items
                .into_iter()
                .enumerate()
                .map(|(index, item)| {
                    T::from_value(item).map_err(|error| error.field(&format!("[{index}]")))
                })
                .collect(),
            other => Err(ConvertError::at(
                "",
                format!("expected array, got {}", kind_of(&other)),
            )),
        }
    }
}

impl<T: JsonConvert> JsonConvert for std::collections::BTreeMap<String, T> {
    fn to_value(&self) -> JsonValue {
        // BTreeMap iteration is sorted: deterministic emit. There is
        // deliberately NO HashMap impl — its order is random per
        // process, which would make golden bytes flaky.
        JsonValue::Object(
            self.iter()
                .map(|(key, value)| (key.clone(), value.to_value()))
                .collect(),
        )
    }

    fn from_value(value: JsonValue) -> Result<Self, ConvertError> {
        match value {
            JsonValue::Object(members) => members
                .into_iter()
                .map(|(key, item)| {
                    T::from_value(item)
                        .map(|converted| (key.clone(), converted))
                        .map_err(|error| error.field(&key))
                })
                .collect(),
            other => Err(ConvertError::at(
                "",
                format!("expected object, got {}", kind_of(&other)),
            )),
        }
    }
}

/// Implement [`JsonConvert`] for a struct from an explicit field schema.
///
/// ```ignore
/// impl_json_struct! { struct Doc {
///     req id: String => "id",
///     opt tags: Vec<String> => "tags",
///     dft strictness: String => "strictness",
///     skip cache_len: usize,
/// } }
/// ```
///
/// Field kinds: `req` is always emitted and missing-on-read is an
/// error; `opt` declares the INNER type of an `Option` field —
/// skipped when `None`, missing-or-null reads as `None` (a
/// non-`Option` field is a compile error in the expansion); `dft`
/// needs `T: Default + PartialEq` — skipped when equal to the
/// default, missing reads as default; `skip` is never emitted and
/// reads as `Default::default` (no wire name). Wire names are
/// explicit literals, listed in schema order on emit. Unknown
/// members are ignored on read and duplicate wire names collapse
/// last-wins (serde defaults).
#[macro_export]
macro_rules! impl_json_struct {
    (struct $name:ident { $($kind:ident $field:ident : $ty:ty $(=> $wire:literal)?),* $(,)? }) => {
        impl $crate::JsonConvert for $name {
            fn to_value(&self) -> $crate::JsonValue {
                let mut members: Vec<(String, $crate::JsonValue)> = Vec::new();
                $(
                    $crate::impl_json_emit_field!(members, $kind, $ty, self.$field $(, $wire)?);
                )*
                $crate::JsonValue::Object(members)
            }
            fn from_value(value: $crate::JsonValue) -> Result<Self, $crate::ConvertError> {
                if !matches!(value, $crate::JsonValue::Object(_)) {
                    return Err($crate::ConvertError::at("", "expected object"));
                }
                let mut holder = value;
                Ok(Self {
                    $(
                        $field: $crate::impl_json_read_field!(holder, $kind, $field, $ty $(, $wire)?),
                    )*
                })
            }
        }
    };
}

/// One field's emit arm for [`impl_json_struct`] (and the struct
/// group of [`impl_json_tagged_enum`]). Not called directly.
#[macro_export]
macro_rules! impl_json_emit_field {
    ($members:ident, req, $ty:ty, $e:expr, $wire:literal) => {
        $members.push(($wire.to_string(), $crate::JsonConvert::to_value(&$e)));
    };
    ($members:ident, opt, $ty:ty, $e:expr, $wire:literal) => {
        if let Some(inner) = &$e {
            $members.push(($wire.to_string(), $crate::JsonConvert::to_value(inner)));
        }
    };
    ($members:ident, dft, $ty:ty, $e:expr, $wire:literal) => {
        if $e != <$ty as Default>::default() {
            $members.push(($wire.to_string(), $crate::JsonConvert::to_value(&$e)));
        }
    };
    ($members:ident, skip, $ty:ty, $e:expr) => {};
}

/// One field's read arm for [`impl_json_struct`] (and the struct
/// group of [`impl_json_tagged_enum`]). `$holder` is the whole
/// [`JsonValue`](crate::JsonValue) object; reads go through
/// [`JsonValue::remove`](crate::JsonValue::remove) (last-wins).
/// Not called directly.
#[macro_export]
macro_rules! impl_json_read_field {
    ($holder:ident, req, $field:ident, $ty:ty, $wire:literal) => {
        match $holder.remove($wire) {
            Some(v) => <$ty as $crate::JsonConvert>::from_value(v).map_err(|e| e.field($wire))?,
            None => {
                return Err($crate::ConvertError::at(
                    $wire,
                    format!("missing required field '{}'", $wire),
                ))
            }
        }
    };
    ($holder:ident, opt, $field:ident, $inner:ty, $wire:literal) => {
        match $holder.remove($wire) {
            Some($crate::JsonValue::Null) => None,
            Some(v) => {
                Some(<$inner as $crate::JsonConvert>::from_value(v).map_err(|e| e.field($wire))?)
            }
            None => None,
        }
    };
    ($holder:ident, dft, $field:ident, $ty:ty, $wire:literal) => {
        match $holder.remove($wire) {
            Some(v) => <$ty as $crate::JsonConvert>::from_value(v).map_err(|e| e.field($wire))?,
            None => Default::default(),
        }
    };
    ($holder:ident, skip, $field:ident, $ty:ty) => {
        Default::default()
    };
}

/// Implement [`JsonConvert`] for a unit-only enum from explicit wire strings.
///
/// ```ignore
/// impl_json_enum! { enum Outcome { Passed => "passed", Failed => "failed" } }
/// ```
///
/// Layout matches serde's externally-tagged unit encoding: a bare
/// JSON string. Unknown strings are errors naming the value.
#[macro_export]
macro_rules! impl_json_enum {
    (enum $name:ident { $($variant:ident => $wire:literal),* $(,)? }) => {
        impl $crate::JsonConvert for $name {
            fn to_value(&self) -> $crate::JsonValue {
                $crate::JsonValue::String(
                    match self {
                        $(Self::$variant => $wire,)*
                    }
                    .to_string(),
                )
            }
            fn from_value(value: $crate::JsonValue) -> Result<Self, $crate::ConvertError> {
                match value {
                    $crate::JsonValue::String(text) => match text.as_str() {
                        $($wire => Ok(Self::$variant),)*
                        other => Err($crate::ConvertError::at(
                            "",
                            format!("unknown variant '{}'", other),
                        )),
                    },
                    _ => Err($crate::ConvertError::at("", "expected string")),
                }
            }
        }
    };
}

/// Implement [`JsonConvert`] for an internally-tagged enum (serde layout).
///
/// Variants group by shape — units, newtypes, structs — because
/// `macro_rules!` cannot expand to match arms; each group shares one
/// literal pattern template:
/// ```ignore
/// impl_json_tagged_enum! { enum Verdict : "kind" {
///     units { InProgress => "in_progress" },
///     newtypes { Wrapped(Inner) => "wrapped" },
///     structs { Named { req answer: String => "answer" } => "named" },
/// } }
/// ```
///
/// Unit encodes as `{"tag":wire}`; newtype inlines the inner
/// object's members plus the tag. The inner type MUST serialize to
/// an object for EVERY value it can hold — anything else is a
/// schema-author bug and panics (the loud equivalent of serde's
/// compile-time rejection). In particular, never use a
/// data-shaped inner (`JsonValue`, `Vec`, scalars): a runtime
/// value of the wrong shape would panic on attacker-influenced
/// data. Struct encodes the tag plus inline fields (same field
/// kinds as [`impl_json_struct`]). Groups after `units` are
/// optional, but a present group needs at least its braces.
#[macro_export]
macro_rules! impl_json_tagged_enum {
    (enum $name:ident : $tag:literal {
        units { $($u:ident => $uw:literal),* $(,)? }
        $(, newtypes { $($n:ident ($nty:ty) => $nw:literal),* $(,)? })?
        $(, structs { $($s:ident { $($kind:ident $field:ident : $fty:ty $(=> $fwire:literal)?),* $(,)? } => $sw:literal),* $(,)? })?
        $(,)?
    }) => {
        impl $crate::JsonConvert for $name {
            fn to_value(&self) -> $crate::JsonValue {
                let mut members: Vec<(String, $crate::JsonValue)> = Vec::new();
                match self {
                    $(
                        Self::$u => {
                            members.push(($tag.to_string(), $crate::JsonValue::String($uw.to_string())));
                        }
                    )*
                    $($(
                        Self::$n(inner) => {
                            match $crate::JsonConvert::to_value(inner) {
                                $crate::JsonValue::Object(pairs) => {
                                    members.extend(pairs);
                                    members.push(($tag.to_string(), $crate::JsonValue::String($nw.to_string())));
                                }
                                // No value echo: the payload could carry
                                // attacker-influenced data into logs.
                                _ => panic!(
                                    "tagged newtype inner must serialize to object"
                                ),
                            }
                        }
                    )*)*
                    $($(
                        Self::$s { $(ref $field),* } => {
                            members.push(($tag.to_string(), $crate::JsonValue::String($sw.to_string())));
                            $(
                                $crate::impl_json_emit_field!(members, $kind, $fty, *$field $(, $fwire)?);
                            )*
                        }
                    )*)*
                }
                $crate::JsonValue::Object(members)
            }
            fn from_value(value: $crate::JsonValue) -> Result<Self, $crate::ConvertError> {
                if !matches!(value, $crate::JsonValue::Object(_)) {
                    return Err($crate::ConvertError::at("", "expected object"));
                }
                let mut holder = value;
                let tag = match holder.remove($tag) {
                    Some($crate::JsonValue::String(text)) => text,
                    Some(_) => return Err($crate::ConvertError::at($tag, "tag must be a string")),
                    None => return Err($crate::ConvertError::at($tag, format!("missing tag '{}'", $tag))),
                };
                match tag.as_str() {
                    $(
                        $uw => Ok(Self::$u),
                    )*
                    $($(
                        $nw => <$nty as $crate::JsonConvert>::from_value(holder).map(Self::$n),
                    )*)*
                    $($(
                        $sw => Ok(Self::$s {
                            $(
                                $field: $crate::impl_json_read_field!(holder, $kind, $field, $fty $(, $fwire)?),
                            )*
                        }),
                    )*)*
                    other => Err($crate::ConvertError::at($tag, format!("unknown variant '{other}'"))),
                }
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    #[derive(Debug, PartialEq)]
    struct Inner {
        flag: bool,
    }
    crate::impl_json_struct! { struct Inner { req flag: bool => "flag" } }

    #[derive(Debug, PartialEq)]
    struct Doc {
        id: String,
        count: u32,
        tags: Option<Vec<String>>,
        strictness: String,
        cache_len: usize,
    }
    crate::impl_json_struct! { struct Doc {
        req id: String => "id",
        req count: u32 => "count",
        opt tags: Vec<String> => "tags",
        dft strictness: String => "strictness",
        skip cache_len: usize,
    } }

    #[derive(Debug, PartialEq)]
    struct Outer {
        doc: Doc,
        inner: Inner,
    }
    crate::impl_json_struct! { struct Outer { req doc: Doc => "doc", req inner: Inner => "inner" } }

    #[derive(Debug, PartialEq, Clone, Copy)]
    enum Outcome {
        Passed,
        Failed,
    }
    crate::impl_json_enum! { enum Outcome { Passed => "passed", Failed => "failed" } }

    #[derive(Debug, PartialEq)]
    enum Verdict {
        InProgress,
        Wrapped(Inner),
        Named { answer: String, score: Option<u32> },
    }
    crate::impl_json_tagged_enum! { enum Verdict : "kind" {
        units { InProgress => "in_progress" },
        newtypes { Wrapped(Inner) => "wrapped" },
        structs { Named { req answer: String => "answer", opt score: u32 => "score" } => "named" },
    } }

    fn doc() -> Doc {
        Doc {
            id: "a".into(),
            count: 1,
            tags: None,
            strictness: String::new(),
            cache_len: 99,
        }
    }

    #[test]
    fn struct_round_trip_with_rename_and_schema_order() {
        #[derive(Debug, PartialEq)]
        struct Ren {
            my_field: String,
        }
        crate::impl_json_struct! { struct Ren { req my_field: String => "myField" } }
        let value = Ren {
            my_field: "x".into(),
        }
        .to_value();
        assert_eq!(
            value,
            JsonValue::Object(vec![("myField".to_string(), JsonValue::String("x".into()))])
        );
        assert_eq!(
            Ren::from_value(value).unwrap(),
            Ren {
                my_field: "x".into()
            }
        );
        // Emit order is schema order, pinned end to end.
        let full = Doc {
            id: "a".into(),
            count: 2,
            tags: Some(vec!["t".into()]),
            strictness: "s".into(),
            cache_len: 0,
        };
        assert_eq!(
            crate::serialize(&full.to_value()).unwrap(),
            r#"{"id":"a","count":2,"tags":["t"],"strictness":"s"}"#
        );
    }

    #[test]
    fn opt_dft_skip_semantics() {
        let value = doc().to_value();
        assert_eq!(value.get("tags"), None);
        assert_eq!(value.get("strictness"), None);
        // skip field never emitted; Default on read.
        assert_eq!(Doc::from_value(value).unwrap().cache_len, 0);

        let full = Doc {
            tags: Some(vec!["t".into()]),
            strictness: "s".into(),
            cache_len: 0,
            ..doc()
        };
        let back = Doc::from_value(full.to_value()).unwrap();
        assert_eq!(back.tags, Some(vec!["t".to_string()]));
        assert_eq!(back.strictness, "s");
        // Explicit null reads as None for opt.
        let nulled = json!({"id": "a", "count": 1, "tags": null});
        assert_eq!(Doc::from_value(nulled).unwrap().tags, None);
    }

    #[test]
    fn missing_required_is_path_error() {
        let err = Doc::from_value(JsonValue::Object(vec![])).unwrap_err();
        assert_eq!(err.path, "id");
        assert!(err.msg.contains("missing required field"));
        assert_eq!(
            format!("{err}"),
            "json convert at id: missing required field 'id'"
        );
    }

    #[test]
    fn nested_structs_compose_with_paths() {
        // cache_len is `skip`: it cannot round-trip, so start at Default.
        let outer = Outer {
            doc: Doc {
                cache_len: 0,
                ..doc()
            },
            inner: Inner { flag: true },
        };
        assert_eq!(Outer::from_value(outer.to_value()).unwrap(), outer);
        // Break the nested doc: error path must name the chain.
        let bad = json!({"doc": {"count": 1}, "inner": {"flag": true}});
        let err = Outer::from_value(bad).unwrap_err();
        assert_eq!(err.path, "doc.id", "{}", err.path);
        // Vec index steps join the same way.
        let bad_item = json!({"id": "a", "count": 1, "tags": ["ok", 7]});
        let err = Doc::from_value(bad_item).unwrap_err();
        assert_eq!(err.path, "tags.[1]", "{}", err.path);
    }

    #[test]
    fn unknown_members_ignored_duplicates_last_wins() {
        let value = JsonValue::Object(vec![
            ("id".to_string(), JsonValue::String("first".into())),
            ("id".to_string(), JsonValue::String("second".into())),
            (
                "count".to_string(),
                JsonValue::Number(JsonNumber::Integer(3)),
            ),
            ("future_field".to_string(), JsonValue::Bool(true)),
        ]);
        let back = Doc::from_value(value).unwrap();
        assert_eq!(back.id, "second");
        assert_eq!(back.count, 3);
    }

    #[test]
    fn int_ranges_reject_out_of_domain() {
        let neg = JsonValue::Number(JsonNumber::Integer(-1));
        assert!(u32::from_value(neg.clone()).is_err());
        assert!(u64::from_value(neg.clone()).is_err());
        assert!(usize::from_value(neg).is_err());
        let big = JsonValue::Number(JsonNumber::Integer(i64::MAX));
        assert!(u32::from_value(big.clone()).is_err());
        assert_eq!(u64::from_value(big).unwrap(), i64::MAX as u64);
        // Float spellings never read as integers (serde parity).
        let frac = JsonValue::Number(JsonNumber::Float(1.5));
        assert!(u32::from_value(frac.clone()).is_err());
        assert!(i64::from_value(frac).is_err());
        // ...but integers widen to floats.
        let whole = JsonValue::Number(JsonNumber::Integer(7));
        assert_eq!(f64::from_value(whole).unwrap(), 7.0);
        // The UInteger arm: big values read as u64, never as signed
        // or narrow (canonical inputs keep it past i64::MAX).
        let huge = JsonValue::Number(JsonNumber::UInteger(u64::MAX));
        assert_eq!(u64::from_value(huge.clone()).unwrap(), u64::MAX);
        assert!(i64::from_value(huge.clone()).is_err());
        assert!(u32::from_value(huge.clone()).is_err());
        assert_eq!(f64::from_value(huge).unwrap(), u64::MAX as f64);
        // A hand-built small UInteger converts by value, not by arm
        // (platform-safe: 7 fits `usize` everywhere).
        let small = JsonValue::Number(JsonNumber::UInteger(7));
        assert_eq!(usize::from_value(small.clone()).unwrap(), 7);
        assert_eq!(i64::from_value(small).unwrap(), 7);
    }

    #[test]
    fn unit_enum_round_trip_and_unknown() {
        assert_eq!(
            Outcome::Passed.to_value(),
            JsonValue::String("passed".into())
        );
        assert_eq!(
            Outcome::from_value(JsonValue::String("failed".into())).unwrap(),
            Outcome::Failed
        );
        let err = Outcome::from_value(JsonValue::String("nope".into())).unwrap_err();
        assert!(err.msg.contains("unknown variant"));
        assert!(Outcome::from_value(JsonValue::Number(JsonNumber::Integer(1))).is_err());
    }

    #[test]
    fn tagged_unit_newtype_struct_round_trip() {
        // Unit.
        let value = Verdict::InProgress.to_value();
        assert_eq!(
            value,
            JsonValue::Object(vec![(
                "kind".to_string(),
                JsonValue::String("in_progress".into())
            )])
        );
        assert_eq!(Verdict::from_value(value).unwrap(), Verdict::InProgress);
        // Newtype: inner members plus tag.
        let value = Verdict::Wrapped(Inner { flag: true }).to_value();
        assert_eq!(
            value.get("kind"),
            Some(&JsonValue::String("wrapped".into()))
        );
        assert_eq!(value.get("flag"), Some(&JsonValue::Bool(true)));
        assert_eq!(
            Verdict::from_value(value).unwrap(),
            Verdict::Wrapped(Inner { flag: true })
        );
        // Struct with inline opt arm.
        let value = Verdict::Named {
            answer: "yes".into(),
            score: None,
        }
        .to_value();
        assert_eq!(value.get("kind"), Some(&JsonValue::String("named".into())));
        assert_eq!(value.get("score"), None);
        assert_eq!(
            Verdict::from_value(value).unwrap(),
            Verdict::Named {
                answer: "yes".into(),
                score: None
            }
        );
        // Tag errors name the tag.
        assert_eq!(
            Verdict::from_value(JsonValue::Object(vec![]))
                .unwrap_err()
                .path,
            "kind"
        );
        let bad = json!({"kind": "bogus"});
        assert!(Verdict::from_value(bad).is_err());
        let mistyped = json!({"kind": 7});
        assert_eq!(Verdict::from_value(mistyped).unwrap_err().path, "kind");
    }

    #[test]
    #[should_panic(expected = "must serialize to object")]
    fn tagged_newtype_rejects_non_object_inner() {
        #[derive(Debug, PartialEq)]
        enum Bad {
            Wrap(String),
        }
        crate::impl_json_tagged_enum! { enum Bad : "kind" {
            units { },
            newtypes { Wrap(String) => "wrap" },
        } }
        // String serializes to a string, not an object: schema bug, loud.
        let _ = Bad::Wrap("x".into()).to_value();
    }

    #[test]
    fn vec_and_option_nest() {
        let full = Doc {
            tags: Some(vec![]),
            ..doc()
        };
        assert_eq!(Doc::from_value(full.to_value()).unwrap().tags, Some(vec![]));
    }

    #[test]
    fn map_round_trip_sorted() {
        use std::collections::BTreeMap;
        let mut map: BTreeMap<String, u32> = BTreeMap::new();
        map.insert("b".into(), 2);
        map.insert("a".into(), 1);
        let value = map.to_value();
        // Sorted emit regardless of insertion order.
        assert_eq!(crate::serialize(&value).unwrap(), r#"{"a":1,"b":2}"#);
        assert_eq!(BTreeMap::<String, u32>::from_value(value).unwrap(), map);
        // Member errors carry the key.
        let bad = json!({"a": 1, "b": "xx"});
        let err = BTreeMap::<String, u32>::from_value(bad).unwrap_err();
        assert_eq!(err.path, "b", "{}", err.path);
    }
}
