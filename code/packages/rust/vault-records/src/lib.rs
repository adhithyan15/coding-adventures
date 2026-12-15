//! # coding_adventures_vault_records — VLT02 typed record schemas
//!
//! ## What this crate does
//!
//! VLT01 (the sealed store) takes opaque `Vec<u8>` plaintext and
//! produces an envelope-encrypted record. That is intentional and
//! flexible — but every application built on the vault would
//! otherwise hand-roll the same struct-to-bytes serialisation, with
//! the same bugs. VLT02 is the typed record layer:
//!
//! * Define a `VaultRecord` trait: typed struct ↔ canonical CBOR
//!   bytes (via the sibling `coding_adventures_canonical_cbor`
//!   crate). Encoding is **deterministic** — the same logical record
//!   always produces the same bytes, which is what VLT01's AEAD AAD
//!   binding needs.
//! * Carry a `content_type` string with every encoded record (e.g.
//!   `"vault/login/v1"`, `"vault/note/v1"`, `"vault/card/v1"`). This
//!   lets the decoder dispatch to the right struct, lets unknown
//!   types pass through as opaque bytes (so an old client doesn't
//!   crash when it sees a `"vault/biometric/v1"` produced by a newer
//!   one), and lets schema migration be a codec concern rather than
//!   a storage concern.
//! * Ship a small set of "first-party" record types covering both
//!   reference targets:
//!     - **End-user password manager** (Bitwarden / 1Password class):
//!       `Login`, `SecureNote`, `Card`, `TotpSeed`.
//!     - **Machine-secret store** (HashiCorp Vault class):
//!       `ApiKey`, `DatabaseCredential`.
//! * Keep ordinary diagnostic formatting inert: typed records and
//!   [`AnyRecord`] retain only their type or variant name plus a fixed
//!   `<redacted>` marker, and [`VaultRecordError`] suppresses input values.
//!
//! Apps register custom types as they need.
//!
//! ## Wire format
//!
//! Every encoded record is a CBOR map of exactly two entries:
//!
//! ```text
//!   {
//!     "t" : <text>,    // content_type, e.g. "vault/login/v1"
//!     "d" : <map>,     // payload — schema-specific fields
//!   }
//! ```
//!
//! Why short keys (`"t"` / `"d"`)? Records are small and stored once
//! per user (often millions per organisation), so two-byte CBOR
//! headers per key matter for total disk + network use. Short keys
//! also mean the canonical-CBOR length-first ordering puts `"d"`
//! before `"t"` deterministically (both are length-1 text strings,
//! tied at length, so bytewise lex breaks the tie: `"d" < "t"`).
//!
//! Why `t` *outside* the payload rather than as a CBOR tag? Tags in
//! the canonical-CBOR profile pass through opaquely and are not
//! interpreted by us; using them for content-typing would mix
//! semantics with structure. Top-level fields are clearer.
//!
//! ## Versioning
//!
//! Content types are suffixed `vN` (e.g. `vault/login/v1`). When a
//! schema evolves, the new version gets a fresh tag. Decoders that
//! understand only v1 see v2 records as `Opaque`. Migration helpers
//! (read v1, return a v2 struct) live alongside the v2 type.
//!
//! ## What this crate does *not* do
//!
//! * No encryption — that's VLT01.
//! * No persistence — that's `storage-core`.
//! * No app-specific record schemas (TOTP timestepping, etc.) —
//!   those are interpretation concerns at the layer above.
//! * No schema validation beyond "decoded the right CBOR shape" —
//!   we don't enforce e.g. "URLs must be valid HTTPS." That's a
//!   higher layer's call.
//!
//! ## Example
//!
//! ```ignore
//! use coding_adventures_vault_records::{Login, encode_record, decode_record, AnyRecord};
//!
//! let login = Login {
//!     title: "GitHub".into(),
//!     username: "ada".into(),
//!     password: "p455w0rd".into(),
//!     urls: vec!["https://github.com".into()],
//!     notes: None,
//! };
//! let bytes = encode_record(&login).unwrap();        // canonical CBOR
//! let back  = decode_record(&bytes).unwrap();         // AnyRecord
//! match back {
//!     AnyRecord::Login(l) => assert_eq!(l, login),
//!     _ => unreachable!(),
//! }
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]

// The panicking `encode` is deliberately not imported here. Every
// encode on a production path in this crate goes through `try_encode`
// so that an oversized or overdeep value is reported rather than
// aborting the process; the tests below import `encode` separately to
// build fixture bytes they already know are in range.
use coding_adventures_canonical_cbor::{
    decode, decode_map_spanned, try_encode, CborError, CborValue,
};
use coding_adventures_zeroize::Zeroize;

// ─────────────────────────────────────────────────────────────────────
// 1. Content-type constants and the `VaultRecord` trait
// ─────────────────────────────────────────────────────────────────────

/// Content type for [`Login`] records.
pub const LOGIN_V1: &str = "vault/login/v1";
/// Content type for [`SecureNote`] records.
pub const SECURE_NOTE_V1: &str = "vault/note/v1";
/// Content type for [`Card`] records.
pub const CARD_V1: &str = "vault/card/v1";
/// Content type for [`TotpSeed`] records.
pub const TOTP_SEED_V1: &str = "vault/totp/v1";
/// Content type for [`ApiKey`] records.
pub const API_KEY_V1: &str = "vault/api-key/v1";
/// Content type for [`DatabaseCredential`] records.
pub const DATABASE_CREDENTIAL_V1: &str = "vault/db-credential/v1";

/// Implemented by every typed record. Defines how the struct maps to
/// the inner CBOR payload (`"d"`).
///
/// Implementors should be careful that `encode_payload(self)` is
/// **deterministic** in the values of `self` — the canonical CBOR
/// encoder takes care of map key ordering, so as long as the
/// `CborValue::Map` you build always carries the same set of keys
/// for a given populated record, encoded bytes will be byte-stable.
pub trait VaultRecord: Sized {
    /// The content-type string this record is tagged with on the
    /// wire, e.g. `"vault/login/v1"`.
    const CONTENT_TYPE: &'static str;

    /// Encode the record's fields into a CBOR value.
    fn encode_payload(&self) -> CborValue;

    /// Reconstruct the record from a decoded CBOR payload.
    /// Returns `Err(VaultRecordError::SchemaMismatch)` when the
    /// payload is missing required fields or has the wrong shape.
    fn decode_payload(payload: &CborValue) -> Result<Self, VaultRecordError>;
}

// ─────────────────────────────────────────────────────────────────────
// 2. Errors
// ─────────────────────────────────────────────────────────────────────

/// Errors returned by [`encode_record`] and [`decode_record`].
///
/// `Display` strings come from this crate's literals — never from
/// the input bytes — to avoid log-injection from malicious payloads.
pub enum VaultRecordError {
    /// Underlying canonical-CBOR codec failed.
    Cbor(CborError),
    /// Top-level structure was not the expected `{"t":…, "d":…}` map.
    NotARecord,
    /// `"t"` was not a text string, or `"d"` was missing.
    BadEnvelope,
    /// `decode_record_as::<T>` was called but the bytes' content
    /// type did not match `T::CONTENT_TYPE`.
    ContentTypeMismatch {
        /// What the caller asked for.
        expected: &'static str,
        /// What the bytes actually said.
        actual: String,
    },
    /// The payload didn't match the schema for the declared content
    /// type — missing required fields, wrong field types, etc.
    SchemaMismatch {
        /// Static description of the violation, e.g. `"Login.username missing"`.
        what: &'static str,
    },
}

impl core::fmt::Debug for VaultRecordError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let variant = match self {
            Self::Cbor(_) => "VaultRecordError::Cbor",
            Self::NotARecord => "VaultRecordError::NotARecord",
            Self::BadEnvelope => "VaultRecordError::BadEnvelope",
            Self::ContentTypeMismatch { .. } => "VaultRecordError::ContentTypeMismatch",
            Self::SchemaMismatch { .. } => "VaultRecordError::SchemaMismatch",
        };
        f.write_str(variant)
    }
}

impl core::fmt::Display for VaultRecordError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            VaultRecordError::Cbor(_) => write!(f, "vault-records: canonical-CBOR codec failed"),
            VaultRecordError::NotARecord => {
                write!(f, "vault-records: top-level item was not a {{t,d}} map")
            }
            VaultRecordError::BadEnvelope => {
                write!(
                    f,
                    "vault-records: envelope is missing or has wrong-typed t/d fields"
                )
            }
            VaultRecordError::ContentTypeMismatch { expected, .. } => {
                // Note: we DO show `expected` (a static literal) but not `actual`,
                // which could in principle contain attacker-controlled bytes.
                // Callers can match on the error variant to inspect `actual`.
                write!(
                    f,
                    "vault-records: content-type mismatch (expected {})",
                    expected
                )
            }
            VaultRecordError::SchemaMismatch { what } => {
                write!(f, "vault-records: schema mismatch — {}", what)
            }
        }
    }
}

impl std::error::Error for VaultRecordError {}

impl From<CborError> for VaultRecordError {
    fn from(e: CborError) -> Self {
        VaultRecordError::Cbor(e)
    }
}

// ─────────────────────────────────────────────────────────────────────
// 2a. Zeroizing CborValue trees
// ─────────────────────────────────────────────────────────────────────
//
// `encode_record` and `decode_record` both build an owned `CborValue`
// tree that, for the six typed record kinds plus opaque pass-through,
// *is* somebody's plaintext: `Login.password`, `Card.number`,
// `TotpSeed.secret`, and friends all pass through a `CborValue::Map`
// on the way to or from the wire. `Login` and its siblings already
// implement `Zeroize` + `Drop` (see section 4 below) so the *typed*
// struct wipes itself. The `CborValue` tree used to build or decode
// it did not: `encode_payload` clones every field into a fresh
// `CborValue::Text`/`CborValue::Bytes`, and `decode_payload` clones
// fields back out of a `CborValue` the codec already fully
// materialised — in both directions, an owned tree of plaintext sits
// in a local variable that dropped through the ordinary, non-wiping
// `Vec`/`String`/`CborValue` destructors.
//
// A round-trip security review once proposed patching this by wiping
// only `try_encode`'s own output buffer on its error path. That fix
// was correctly rejected as incomplete by construction: the same
// plaintext also sits in the *caller's* `CborValue` tree (`envelope`
// in `encode_record`, `payload` in `decode_record`), which the
// encoder's error path cannot reach and which is still fully built
// and dropped unwiped even when the encoder *succeeds*.
//
// The real fix has to live on the caller side, for a structural
// reason: `CborValue` is defined in `canonical-cbor`, which is
// deliberately zero-dependency (see CBR01 and that crate's own
// module doc) so it stays usable from arbitrarily constrained
// contexts, including the C/C++ reference oracles it ships alongside.
// It cannot depend on `coding_adventures_zeroize` to provide
// `impl Zeroize for CborValue` itself, and no third crate can supply
// that impl either — neither the `Zeroize` trait nor the `CborValue`
// type is local to this crate, so Rust's orphan rule forbids
// `impl coding_adventures_zeroize::Zeroize for CborValue` from
// showing up here. `zeroize_cbor_value` and `SecretCborValue` below
// sidestep the rule the ordinary way: the *wrapper type* is local to
// this crate, so its `Drop` impl needs no permission from either the
// trait's or `CborValue`'s home crate.
//
// `zeroize_cbor_value`'s match has **no wildcard arm** on purpose: if
// canonical-cbor ever grows a tenth `CborValue` variant (its own docs
// name floats as future work), this function fails to compile until
// the new arm is added here, rather than silently leaving a class of
// plaintext unwiped. See the `zeroize_cbor_value_wipes_every_variant`
// test below for the same exhaustiveness check applied at the call
// site, and `secret_cbor_value_drop_runs_even_on_panic_unwind` for
// proof `SecretCborValue`'s `Drop` fires on every exit path — the
// gap the rejected error-path-only quick fix left open.

/// Recursively wipe every owned `Text`/`Bytes` buffer reachable from a
/// `CborValue` tree, through any nesting of `Array`, `Map` (both keys
/// and values), and `Tag`.
///
/// `Unsigned`, `Negative`, `Bool`, and `Null` carry no owned heap
/// buffer — a `u64`/`bool` lives inline in the enum, nothing to wipe —
/// so those arms are no-ops kept only so the match stays exhaustive.
fn zeroize_cbor_value(value: &mut CborValue) {
    match value {
        CborValue::Text(s) => s.zeroize(),
        CborValue::Bytes(b) => b.zeroize(),
        CborValue::Array(items) => {
            for item in items.iter_mut() {
                zeroize_cbor_value(item);
            }
        }
        CborValue::Map(entries) => {
            for (k, v) in entries.iter_mut() {
                zeroize_cbor_value(k);
                zeroize_cbor_value(v);
            }
        }
        CborValue::Tag(_, inner) => zeroize_cbor_value(inner),
        CborValue::Unsigned(_) | CborValue::Negative(_) | CborValue::Bool(_) | CborValue::Null => {}
    }
}

/// Owns a `CborValue` tree that may hold plaintext secrets and wipes
/// it, recursively, when the guard drops.
///
/// This is `Zeroizing<CborValue>` in everything but name — `CborValue`
/// cannot itself implement the sibling crate's `Zeroize` trait (see
/// the section comment above), so this crate provides the equivalent
/// guarantee with a local newtype instead. `Deref` gives ordinary
/// read access (`&secret_cbor_value` coerces to `&CborValue`) so
/// callers pass it straight through to `expect_map`, `try_encode`,
/// and every `VaultRecord::decode_payload` without change.
struct SecretCborValue(CborValue);

impl SecretCborValue {
    fn new(value: CborValue) -> Self {
        Self(value)
    }
}

impl core::ops::Deref for SecretCborValue {
    type Target = CborValue;

    fn deref(&self) -> &CborValue {
        &self.0
    }
}

impl Drop for SecretCborValue {
    fn drop(&mut self) {
        #[cfg(test)]
        SECRET_CBOR_VALUE_DROPS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        zeroize_cbor_value(&mut self.0);
    }
}

/// Test-only counter proving `SecretCborValue::drop` actually ran,
/// without reading through a pointer into memory the real `Drop` has
/// already deallocated (which would be undefined behaviour, and this
/// crate is `#![forbid(unsafe_code)]` besides). See
/// `secret_cbor_value_drop_runs_even_on_panic_unwind` below.
#[cfg(test)]
static SECRET_CBOR_VALUE_DROPS: core::sync::atomic::AtomicUsize =
    core::sync::atomic::AtomicUsize::new(0);

// ─────────────────────────────────────────────────────────────────────
// 3. Top-level encode / decode
// ─────────────────────────────────────────────────────────────────────

/// Encode a `VaultRecord` to canonical CBOR bytes with its
/// content-type tag. Output is deterministic.
///
/// # Why this returns a `Result`
///
/// A well-typed Rust struct looks like it should always encode, and
/// yet two ceilings sit on either side of this function and disagree:
///
/// ```text
///   canonical-cbor  MAX_ENCODED_SIZE  =  1 MiB   per encoded value
///   vault-pm        MAX_PLAINTEXT_BYTES = 16 MiB   per sealed object
/// ```
///
/// The application's gate is sixteen times the codec's, and nothing
/// reconciles them because they answer different questions — one
/// bounds an AEAD frame, the other bounds the encoder's own
/// denial-of-service exposure. Between them lies a band of record
/// sizes that are legal to hold and legal to decode but **illegal to
/// encode**.
///
/// That band is reachable, not theoretical. A peer device with a
/// larger framing budget can author a `Login` with a 2 MiB password;
/// it seals, syncs, and decodes here without complaint. The next
/// command that re-serialises it — `item edit`, any of the seven
/// authored conflict merges, `conflict choose`, `history restore`,
/// `export` — arrives back at this function.
///
/// So the encode is reported through an error channel rather than by
/// panicking. Failing closed loses one record; panicking loses the
/// process, and because the record stays in the store the abort
/// repeats on every later command against that vault. This mirrors
/// the rule already applied to [`encode_opaque`] and to
/// [`decode_record`]'s opaque arm.
///
/// No partial output escapes: `try_encode` builds into its own buffer
/// and returns `Err` without bytes, so a refused record can never be
/// mistaken for a truncated-but-whole one.
pub fn encode_record<T: VaultRecord>(rec: &T) -> Result<Vec<u8>, VaultRecordError> {
    // `envelope` holds a full plaintext clone of `rec`'s fields (see the
    // section 2a comment above) for exactly as long as it takes
    // `try_encode` to read it. `SecretCborValue`'s `Drop` wipes that
    // clone whether `try_encode` succeeds or the `?` below returns
    // early on failure — both are "the relevant caller-side scope
    // ends," and both used to leave the clone sitting in freed heap.
    let envelope = SecretCborValue::new(CborValue::Map(vec![
        (CborValue::text("t"), CborValue::text(T::CONTENT_TYPE)),
        (CborValue::text("d"), rec.encode_payload()),
    ]));
    Ok(try_encode(&envelope)?)
}

/// Decode any vault record. Returns an [`AnyRecord`] which
/// pattern-matches on the content type. Unknown types are returned
/// as `AnyRecord::Opaque` so old clients do not crash on records
/// produced by newer ones.
///
/// # Why a schema mismatch on a *known* content type does not fail
///
/// A payload tagged with a first-party content type (e.g.
/// `vault/login/v1`) but missing a required field, or carrying a
/// field of the wrong shape, used to make this function return
/// `Err(SchemaMismatch)`. That looks like the correct behaviour in
/// isolation — the bytes genuinely are not a `Login` — but one layer
/// up it repeats the exact defect this function's opaque arm was
/// fixed for (see the comment below): `decode_record` runs during
/// vault *open*, and the caller (`decode_live` in the application
/// layer) mapped every decode error, `SchemaMismatch` included, to
/// `IntegrityFailure`. One peer authoring a `Login` with a missing
/// `password` field denied the whole vault, not just that one item —
/// the identical blast radius as the oversized-opaque bug, reached
/// through a different door.
///
/// Unlike the oversized-opaque case, there is no "return the original
/// bytes as the same type" escape hatch here: the payload cannot be
/// materialised as a `Login` at all, by definition. What *is* available
/// is the same technique the opaque arm already uses — the payload's
/// own already-validated CBOR bytes, sliced rather than re-encoded —
/// just attached to a new [`AnyRecord::Quarantined`] variant instead of
/// a typed struct. The record is still identifiable (its declared
/// content type is retained) and still round-trips losslessly (its
/// bytes are retained verbatim); it just cannot be interpreted as the
/// schema it claims. That is enough for the vault to open, for the item
/// to be listed, and for it to be deleted — the same floor `Opaque`
/// already stands on.
///
/// Only [`VaultRecordError::SchemaMismatch`] is treated this way. Any
/// other error from a typed decoder still fails `decode_record` outright,
/// because `VaultRecord::decode_payload` is documented to return
/// `SchemaMismatch` and nothing else — this is a defensive branch, not a
/// currently-reachable one, kept so a future decoder that starts
/// returning some other error is not silently swallowed into quarantine.
pub fn decode_record(bytes: &[u8]) -> Result<AnyRecord, VaultRecordError> {
    let (content_type, payload, payload_span) = split_envelope(bytes)?;
    // Decode a known first-party type, quarantining a schema mismatch
    // instead of propagating it. See the function doc comment above.
    macro_rules! typed_or_quarantine {
        ($ctor:expr) => {
            match $ctor(&payload) {
                Ok(record) => record,
                Err(VaultRecordError::SchemaMismatch { what }) => {
                    return Ok(AnyRecord::Quarantined {
                        content_type,
                        payload_bytes: bytes[payload_span].to_vec(),
                        reason: what,
                    })
                }
                Err(other) => return Err(other),
            }
        };
    }
    Ok(match content_type.as_str() {
        LOGIN_V1 => AnyRecord::Login(typed_or_quarantine!(Login::decode_payload)),
        SECURE_NOTE_V1 => AnyRecord::SecureNote(typed_or_quarantine!(SecureNote::decode_payload)),
        CARD_V1 => AnyRecord::Card(typed_or_quarantine!(Card::decode_payload)),
        TOTP_SEED_V1 => AnyRecord::TotpSeed(typed_or_quarantine!(TotpSeed::decode_payload)),
        API_KEY_V1 => AnyRecord::ApiKey(typed_or_quarantine!(ApiKey::decode_payload)),
        DATABASE_CREDENTIAL_V1 => {
            AnyRecord::DatabaseCredential(typed_or_quarantine!(DatabaseCredential::decode_payload))
        }
        // Unknown / app-specific / future-version: hand back the
        // payload's own bytes and return as opaque.
        //
        // # Why this slices instead of re-encoding
        //
        // The obvious spelling is `try_encode(&payload)`, and this
        // function used to be written that way. It was the most severe
        // defect in the codec, because it could refuse a record the
        // decoder had just accepted:
        //
        // ```text
        //   canonical-cbor  MAX_ENCODED_SIZE    =  1 MiB   (encoder only)
        //   vault-pm        MAX_PLAINTEXT_BYTES = 16 MiB   (what we hold)
        // ```
        //
        // `decode` has no matching input-length bound, so an opaque
        // payload anywhere between those two numbers reads back fine and
        // then fails to re-encode. Every such record is undecodable
        // rather than merely unwritable — and this decode runs during
        // vault *open*, before any session exists, so a single synced
        // peer record denied the whole vault permanently, with no
        // session to delete it from and no export to escape through.
        //
        // Nothing needed re-encoding in the first place. The payload
        // arrived through the strict canonical decoder, which enforces
        // every rule the encoder applies, so its bytes already are the
        // one legal spelling of that value — exactly what `try_encode`
        // would have returned, byte for byte. Taking the sub-slice keeps
        // that guarantee (`encode_opaque` still round trips to the same
        // wire form) and drops the only failure mode, since slicing a
        // range the parser itself measured cannot fail on any input that
        // decoded at all.
        //
        // The record is still too large for this product to *write*.
        // That refusal stays where it belongs, in `encode_opaque` and
        // `encode_record`, where it costs one record rather than the
        // vault.
        _ => AnyRecord::Opaque {
            content_type,
            payload_bytes: bytes[payload_span].to_vec(),
        },
    })
}

/// Decode bytes as a specific known record type. Returns
/// [`VaultRecordError::ContentTypeMismatch`] if the content type
/// doesn't match `T::CONTENT_TYPE`.
pub fn decode_record_as<T: VaultRecord>(bytes: &[u8]) -> Result<T, VaultRecordError> {
    let (content_type, payload, _) = split_envelope(bytes)?;
    if content_type != T::CONTENT_TYPE {
        return Err(VaultRecordError::ContentTypeMismatch {
            expected: T::CONTENT_TYPE,
            actual: content_type,
        });
    }
    T::decode_payload(&payload)
}

/// Helper: peel off the `{t, d}` envelope.
///
/// Returns the content type, the decoded payload, and the byte range the
/// payload's encoding occupied inside `bytes`. Both public decoders go
/// through here, so there is exactly one answer to "which bytes are a
/// record" and the typed and opaque paths cannot drift into accepting
/// different inputs.
fn split_envelope(
    bytes: &[u8],
) -> Result<(String, SecretCborValue, core::ops::Range<usize>), VaultRecordError> {
    // Anything that is not a two-entry map is not a record envelope. A
    // shape mismatch is `Ok(None)` from the codec and a violation of the
    // canonical profile is `Err`, and the two stay distinct here.
    let Some(entries) = decode_map_spanned(bytes)? else {
        return Err(VaultRecordError::NotARecord);
    };
    if entries.len() != 2 {
        return Err(VaultRecordError::NotARecord);
    }
    let mut t: Option<String> = None;
    // Wrapped the instant the plaintext value under `"d"` is captured,
    // not after `split_envelope` returns successfully: `d` can also be
    // dropped un-returned if the envelope's *other* entry turns out to
    // be malformed (`BadEnvelope` below). `Option<SecretCborValue>`'s
    // own drop glue wipes it on that path too, which a wipe placed only
    // at the bottom of this function, after the final `match`, would
    // have missed.
    let mut d: Option<(SecretCborValue, core::ops::Range<usize>)> = None;
    let mut malformed = false;
    // This loop deliberately never `return`s early, even on a shape it
    // is about to reject. A security review of an earlier version of
    // this function (which *did* `return Err(...)` from inside the
    // loop body) found that doing so leaks: `for entry in entries`
    // desugars to `IntoIterator::into_iter(entries)`, and an early
    // `return` abandons that iterator mid-walk. Any entry the loop
    // hadn't reached yet is still owned by the iterator and drops
    // through ordinary, non-wiping `Drop` when the function unwinds —
    // bypassing every explicit `zeroize_cbor_value` call in the body
    // entirely, for both that entry's key *and* its value. With exactly
    // two entries this is reachable: an envelope whose first
    // (canonically-ordered) entry has an unrecognised key bails before
    // the second entry — which could legitimately be `"d"` — is ever
    // inspected. So instead this loop always visits every entry,
    // wiping or capturing each one before moving to the next, and only
    // decides what to return *after* the loop has fully drained
    // `entries`. `malformed` records "reject at the end" without ever
    // walking away from an entry mid-iteration.
    for mut entry in entries {
        // Every key is read only to classify the entry, never returned
        // to the caller (the two legal ones are the literal `"t"`/`"d"`
        // constants), so it is always wiped immediately after — even
        // though `"t"`/`"d"` are not secrets, this keeps the "everything
        // this loop touches gets wiped, no exceptions" invariant simple
        // to audit rather than special-casing "looks secret."
        let is_t = matches!(&entry.key, CborValue::Text(s) if s == "t");
        let is_d = matches!(&entry.key, CborValue::Text(s) if s == "d");
        zeroize_cbor_value(&mut entry.key);

        if is_t {
            match entry.value {
                CborValue::Text(s) => t = Some(s),
                mut other => {
                    // Malformed `"t"`: whatever this decoded to is
                    // still somebody's decrypted plaintext, just filed
                    // under the wrong key. Wipe it before the shape
                    // mismatch is reported.
                    zeroize_cbor_value(&mut other);
                    malformed = true;
                }
            }
        } else if is_d {
            d = Some((SecretCborValue::new(entry.value), entry.value_span));
        } else {
            // Unrecognised key. The value under it is still decrypted
            // plaintext (this envelope's own siblings decoded through
            // the same call), so it gets the same wipe as every other
            // rejected shape here.
            zeroize_cbor_value(&mut entry.value);
            malformed = true;
        }
    }
    if malformed {
        return Err(VaultRecordError::BadEnvelope);
    }
    match (t, d) {
        (Some(t), Some((d, span))) => Ok((t, d, span)),
        _ => Err(VaultRecordError::BadEnvelope),
    }
}

/// One of the known record types, an opaque pass-through for content
/// types this crate doesn't recognise, or a quarantined record whose
/// declared type it recognises but whose payload doesn't parse as
/// that type's schema.
#[derive(Clone, PartialEq, Eq)]
pub enum AnyRecord {
    /// `vault/login/v1`
    Login(Login),
    /// `vault/note/v1`
    SecureNote(SecureNote),
    /// `vault/card/v1`
    Card(Card),
    /// `vault/totp/v1`
    TotpSeed(TotpSeed),
    /// `vault/api-key/v1`
    ApiKey(ApiKey),
    /// `vault/db-credential/v1`
    DatabaseCredential(DatabaseCredential),
    /// Any other content type — the bytes here are the canonical-
    /// CBOR re-encoding of the inner payload (so a roundtrip through
    /// `decode_record` then re-emitting via `encode_opaque` is
    /// byte-stable).
    Opaque {
        /// The content_type string from the wire.
        content_type: String,
        /// The canonical-CBOR-encoded payload bytes.
        payload_bytes: Vec<u8>,
    },
    /// A first-party content type (`vault/login/v1` and friends) whose
    /// payload does not decode as that type's schema — a required field
    /// missing, or present with the wrong shape.
    ///
    /// This differs from `Opaque` in *why* the type could not be
    /// materialised: `Opaque` means "this crate doesn't recognise the
    /// content type at all," which is an ordinary forward-compatibility
    /// case (an older client seeing a newer peer's record). `Quarantined`
    /// means "this crate recognises the content type and the payload is
    /// still wrong," which only happens if a peer authored a malformed
    /// record — by bug or by malice. The two get the same downstream
    /// treatment (visible in `item list`, redacted in `item show`,
    /// deletable, inert in search) because a caller's remedy is the same
    /// either way — it cannot repair the record, only remove it — but
    /// they are kept as distinct variants because *why* a record is
    /// unreadable is worth preserving for diagnostics, and conflating
    /// the two would make "how many records has this vault received
    /// that this client cannot even parse against its own claimed type"
    /// unanswerable.
    Quarantined {
        /// The content_type string from the wire (one of this crate's
        /// own `*_V1` constants — otherwise decoding would have taken
        /// the `Opaque` arm instead).
        content_type: String,
        /// The payload's own canonical-CBOR bytes, sliced rather than
        /// re-encoded for the same reason `Opaque`'s are: the bytes came
        /// from the strict canonical decoder, so they already are the
        /// one legal spelling of that value, and slicing a
        /// parser-measured range cannot fail on input that decoded.
        payload_bytes: Vec<u8>,
        /// Static description of what went wrong, e.g.
        /// `"Login.password missing"`. Never attacker-controlled text —
        /// it is always one of a fixed set of literals defined by this
        /// crate's own typed decoders.
        reason: &'static str,
    },
}

impl core::fmt::Debug for AnyRecord {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let variant = match self {
            Self::Login(_) => "AnyRecord::Login(<redacted>)",
            Self::SecureNote(_) => "AnyRecord::SecureNote(<redacted>)",
            Self::Card(_) => "AnyRecord::Card(<redacted>)",
            Self::TotpSeed(_) => "AnyRecord::TotpSeed(<redacted>)",
            Self::ApiKey(_) => "AnyRecord::ApiKey(<redacted>)",
            Self::DatabaseCredential(_) => "AnyRecord::DatabaseCredential(<redacted>)",
            Self::Opaque { .. } => "AnyRecord::Opaque(<redacted>)",
            Self::Quarantined { .. } => "AnyRecord::Quarantined(<redacted>)",
        };
        f.write_str(variant)
    }
}

/// Known high-level record kind without carrying record values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultRecordKind {
    /// `vault/login/v1`
    Login,
    /// `vault/note/v1`
    SecureNote,
    /// `vault/card/v1`
    Card,
    /// `vault/totp/v1`
    TotpSeed,
    /// `vault/api-key/v1`
    ApiKey,
    /// `vault/db-credential/v1`
    DatabaseCredential,
    /// Unknown, app-specific, or future-version content type.
    Opaque,
    /// A first-party content type whose payload failed schema decode.
    Quarantined,
}

impl VaultRecordKind {
    /// Static content type for first-party records.
    ///
    /// Returns `None` for `Quarantined` even though the record's *wire*
    /// content type is one of this crate's own `*_V1` constants — this
    /// method returns a `&'static str` and a quarantined record's content
    /// type is only known at runtime (it is read straight off `AnyRecord`,
    /// same as `Opaque`'s). Use `AnyRecord`'s own content-type accessor
    /// (in the application layer) when the dynamic string is needed.
    pub fn content_type(self) -> Option<&'static str> {
        match self {
            Self::Login => Some(LOGIN_V1),
            Self::SecureNote => Some(SECURE_NOTE_V1),
            Self::Card => Some(CARD_V1),
            Self::TotpSeed => Some(TOTP_SEED_V1),
            Self::ApiKey => Some(API_KEY_V1),
            Self::DatabaseCredential => Some(DATABASE_CREDENTIAL_V1),
            Self::Opaque | Self::Quarantined => None,
        }
    }

    /// True for first-party records understood by this crate.
    ///
    /// `Quarantined` is `false` here even though its wire content type
    /// names a first-party schema: this predicate means "successfully
    /// decoded as one of the six typed schemas," and a quarantined
    /// record by definition did not.
    pub fn is_first_party(self) -> bool {
        self.content_type().is_some()
    }

    /// True for password-manager-shaped first-party records.
    pub fn is_password_manager_record(self) -> bool {
        matches!(
            self,
            Self::Login | Self::SecureNote | Self::Card | Self::TotpSeed
        )
    }

    /// True for machine-secret-store first-party records.
    pub fn is_machine_secret_record(self) -> bool {
        matches!(self, Self::ApiKey | Self::DatabaseCredential)
    }
}

/// Value-redacted record inventory data for host/store planning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaultRecordSummary {
    /// Record kind, or [`VaultRecordKind::Opaque`] for unknown content types.
    pub kind: VaultRecordKind,
    /// Number of fields that this crate treats as secret-bearing.
    pub secret_field_count: usize,
    /// Number of present optional fields.
    pub optional_field_count: usize,
    /// Number of repeated string items, such as URLs or scopes.
    pub list_item_count: usize,
    /// Whether the record carries an expiry timestamp.
    pub has_expiry: bool,
    /// Whether the record carries a lease reference.
    pub has_lease: bool,
    /// Length of an opaque or quarantined record's content type. Zero for
    /// records decoded as one of the six typed schemas.
    pub opaque_content_type_len: usize,
    /// Canonical-CBOR payload byte length for opaque or quarantined
    /// records. Zero for records decoded as one of the six typed schemas.
    pub opaque_payload_bytes: usize,
}

impl VaultRecordSummary {
    /// True when the record is decoded as a first-party schema.
    pub fn is_first_party(&self) -> bool {
        self.kind.is_first_party()
    }

    /// True when the record belongs to the password-manager schema family.
    pub fn is_password_manager_record(&self) -> bool {
        self.kind.is_password_manager_record()
    }

    /// True when the record belongs to the machine-secret schema family.
    pub fn is_machine_secret_record(&self) -> bool {
        self.kind.is_machine_secret_record()
    }

    /// True when at least one secret-bearing field is present.
    pub fn carries_sensitive_fields(&self) -> bool {
        self.secret_field_count > 0
    }

    /// True when the record is opaque to this crate.
    pub fn is_opaque(&self) -> bool {
        self.kind == VaultRecordKind::Opaque
    }

    /// True when the record's declared type is known but its payload
    /// failed schema decode.
    pub fn is_quarantined(&self) -> bool {
        self.kind == VaultRecordKind::Quarantined
    }
}

impl AnyRecord {
    /// Return the value-redacted kind for this record.
    pub fn kind(&self) -> VaultRecordKind {
        match self {
            Self::Login(_) => VaultRecordKind::Login,
            Self::SecureNote(_) => VaultRecordKind::SecureNote,
            Self::Card(_) => VaultRecordKind::Card,
            Self::TotpSeed(_) => VaultRecordKind::TotpSeed,
            Self::ApiKey(_) => VaultRecordKind::ApiKey,
            Self::DatabaseCredential(_) => VaultRecordKind::DatabaseCredential,
            Self::Opaque { .. } => VaultRecordKind::Opaque,
            Self::Quarantined { .. } => VaultRecordKind::Quarantined,
        }
    }

    /// Return value-redacted inventory data without cloning secret values.
    pub fn summary(&self) -> VaultRecordSummary {
        match self {
            Self::Login(record) => VaultRecordSummary {
                kind: VaultRecordKind::Login,
                secret_field_count: 1,
                optional_field_count: usize::from(record.notes.is_some()),
                list_item_count: record.urls.len(),
                has_expiry: false,
                has_lease: false,
                opaque_content_type_len: 0,
                opaque_payload_bytes: 0,
            },
            Self::SecureNote(_) => VaultRecordSummary {
                kind: VaultRecordKind::SecureNote,
                secret_field_count: 1,
                optional_field_count: 0,
                list_item_count: 0,
                has_expiry: false,
                has_lease: false,
                opaque_content_type_len: 0,
                opaque_payload_bytes: 0,
            },
            Self::Card(record) => VaultRecordSummary {
                kind: VaultRecordKind::Card,
                secret_field_count: 2,
                optional_field_count: usize::from(record.billing_zip.is_some()),
                list_item_count: 0,
                has_expiry: false,
                has_lease: false,
                opaque_content_type_len: 0,
                opaque_payload_bytes: 0,
            },
            Self::TotpSeed(record) => VaultRecordSummary {
                kind: VaultRecordKind::TotpSeed,
                secret_field_count: 1,
                optional_field_count: usize::from(record.issuer.is_some()),
                list_item_count: 0,
                has_expiry: false,
                has_lease: false,
                opaque_content_type_len: 0,
                opaque_payload_bytes: 0,
            },
            Self::ApiKey(record) => VaultRecordSummary {
                kind: VaultRecordKind::ApiKey,
                secret_field_count: 1,
                optional_field_count: usize::from(record.expires_at.is_some()),
                list_item_count: record.scopes.len(),
                has_expiry: record.expires_at.is_some(),
                has_lease: false,
                opaque_content_type_len: 0,
                opaque_payload_bytes: 0,
            },
            Self::DatabaseCredential(record) => VaultRecordSummary {
                kind: VaultRecordKind::DatabaseCredential,
                secret_field_count: 1,
                optional_field_count: usize::from(record.database.is_some())
                    + usize::from(record.lease_id.is_some())
                    + usize::from(record.expires_at.is_some()),
                list_item_count: 0,
                has_expiry: record.expires_at.is_some(),
                has_lease: record.lease_id.is_some(),
                opaque_content_type_len: 0,
                opaque_payload_bytes: 0,
            },
            Self::Opaque {
                content_type,
                payload_bytes,
            } => VaultRecordSummary {
                kind: VaultRecordKind::Opaque,
                secret_field_count: 0,
                optional_field_count: 0,
                list_item_count: 0,
                has_expiry: false,
                has_lease: false,
                opaque_content_type_len: content_type.len(),
                opaque_payload_bytes: payload_bytes.len(),
            },
            Self::Quarantined {
                content_type,
                payload_bytes,
                reason: _,
            } => VaultRecordSummary {
                kind: VaultRecordKind::Quarantined,
                secret_field_count: 0,
                optional_field_count: 0,
                list_item_count: 0,
                has_expiry: false,
                has_lease: false,
                opaque_content_type_len: content_type.len(),
                opaque_payload_bytes: payload_bytes.len(),
            },
        }
    }
}

impl Zeroize for AnyRecord {
    fn zeroize(&mut self) {
        match self {
            AnyRecord::Login(r) => r.zeroize(),
            AnyRecord::SecureNote(r) => r.zeroize(),
            AnyRecord::Card(r) => r.zeroize(),
            AnyRecord::TotpSeed(r) => r.zeroize(),
            AnyRecord::ApiKey(r) => r.zeroize(),
            AnyRecord::DatabaseCredential(r) => r.zeroize(),
            AnyRecord::Opaque {
                content_type,
                payload_bytes,
            } => {
                content_type.zeroize();
                payload_bytes.zeroize();
            }
            AnyRecord::Quarantined {
                content_type,
                payload_bytes,
                reason: _,
            } => {
                // `reason` is a `&'static str` literal owned by this
                // crate's own source, never attacker-controlled, so
                // there is nothing to wipe there. `content_type` and
                // `payload_bytes` came off the wire and get the same
                // treatment as `Opaque`'s.
                content_type.zeroize();
                payload_bytes.zeroize();
            }
        }
    }
}

// NOTE: `AnyRecord` does NOT implement `Drop`. Adding Drop to the
// enum would prevent callers from move-destructuring its variants
// (`match any { AnyRecord::Login(l) => l }` — which moves the inner
// Login out — would fail to compile). Instead, each typed variant
// (`Login`, `Card`, etc.) implements `Drop` *itself*, so when an
// `AnyRecord` is dropped, the typed inner record drops in the
// normal enum-drop order and its Drop wipes. The one exception is
// `AnyRecord::Opaque { content_type, payload_bytes }` — by
// definition we don't know what type those bytes encode, so this
// crate does not assume they are sensitive. If a caller decides
// they ARE sensitive (because they came from a known but
// future-version content type), the caller should call
// `.zeroize()` explicitly via the `Zeroize` trait impl above
// before letting the value drop.
//
// `AnyRecord::Quarantined { content_type, payload_bytes, reason }`
// gets the same non-`Drop` treatment for the same structural reason
// (no typed struct to hold a per-type `Drop`), but unlike `Opaque` its
// bytes usually ARE known to be sensitive: the declared content type
// names one of this crate's own secret-bearing schemas (a `Login`
// missing its `password` field, say, still has a *username* sitting in
// `payload_bytes`). Callers that materialise a `Quarantined` record —
// today, only `decode_record`'s typed-dispatch arms — should treat its
// `payload_bytes` as sensitive by default and hold it the same way they
// would hold the typed record it failed to become (e.g. wrapped in
// `Zeroizing<_>`), rather than assuming safety the way `Opaque`'s
// genuinely-unknown-type bytes get to.

/// Re-encode an [`AnyRecord::Opaque`] back to its full
/// envelope-wrapped canonical CBOR bytes. Useful for forwarding a
/// record of unknown type without losing it.
///
/// Wrapping costs one level of nesting, so a payload that decodes at
/// exactly the decoder's depth limit is one level too deep to encode
/// inside the envelope. That is reported through this function's
/// existing error channel rather than by panicking: `payload_bytes`
/// can come from a caller that authored it, not only from the wire,
/// and no input should be able to abort the process.
pub fn encode_opaque(
    content_type: &str,
    payload_bytes: &[u8],
) -> Result<Vec<u8>, VaultRecordError> {
    // `payload_bytes` here is frequently a `Quarantined`/`Opaque`
    // record's own plaintext (see that variant's doc comment on
    // `AnyRecord`), so `payload` and the `envelope` it moves into get
    // the same `SecretCborValue` wipe-on-drop treatment as
    // `encode_record`'s tree.
    let payload = decode(payload_bytes)?;
    let envelope = SecretCborValue::new(CborValue::Map(vec![
        (
            CborValue::text("t"),
            CborValue::text(content_type.to_string()),
        ),
        (CborValue::text("d"), payload),
    ]));
    Ok(try_encode(&envelope)?)
}

// ─────────────────────────────────────────────────────────────────────
// 4. Concrete record types
// ─────────────────────────────────────────────────────────────────────
//
// Pattern: each struct holds plain Rust types. `encode_payload`
// builds a canonical CborValue::Map with explicit keys; the encoder
// will sort them. `decode_payload` walks the entries by key name and
// materialises the struct. Unknown extra keys are tolerated (forward-
// compat: a v1.1 might add fields). Required-but-missing keys raise
// SchemaMismatch with a static `what`.
//
// Sensitive fields (passwords, secrets, seeds) implement Zeroize via
// the sibling crate. Drop is triggered by the typical Vec/String
// drop chain; the higher Vault layer wraps records in Zeroizing<…>
// when it holds them in memory.

/// A login (username + password + URLs) in the password-manager use
/// case. Reference shape: Bitwarden's `Login` / 1Password's
/// `LoginItem`.
#[derive(Clone, PartialEq, Eq)]
pub struct Login {
    /// Display title for the entry.
    pub title: String,
    /// Username / email / handle that goes in the username field.
    pub username: String,
    /// The password. Sensitive; zeroized on drop via the wrapping
    /// `Zeroize` impl.
    pub password: String,
    /// One or more URLs the credential is for. Not validated;
    /// scheme matching is the application's job.
    pub urls: Vec<String>,
    /// Free-form notes. Optional.
    pub notes: Option<String>,
}

impl Zeroize for Login {
    fn zeroize(&mut self) {
        self.title.zeroize();
        self.username.zeroize();
        self.password.zeroize();
        for u in self.urls.iter_mut() {
            u.zeroize();
        }
        // After wiping each URL string's heap buffer, replace the
        // Vec itself with a fresh empty one so the Vec's *own*
        // backing allocation (an array of String header triples) is
        // freed, not just element-cleared.
        self.urls = Vec::new();
        if let Some(n) = self.notes.as_mut() {
            n.zeroize();
        }
        self.notes = None;
    }
}

impl Drop for Login {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl VaultRecord for Login {
    const CONTENT_TYPE: &'static str = LOGIN_V1;

    fn encode_payload(&self) -> CborValue {
        let mut entries = vec![
            (
                CborValue::text("title"),
                CborValue::text(self.title.clone()),
            ),
            (
                CborValue::text("username"),
                CborValue::text(self.username.clone()),
            ),
            (
                CborValue::text("password"),
                CborValue::text(self.password.clone()),
            ),
            (
                CborValue::text("urls"),
                CborValue::Array(
                    self.urls
                        .iter()
                        .map(|u| CborValue::text(u.clone()))
                        .collect(),
                ),
            ),
        ];
        if let Some(n) = &self.notes {
            entries.push((CborValue::text("notes"), CborValue::text(n.clone())));
        }
        CborValue::Map(entries)
    }

    fn decode_payload(payload: &CborValue) -> Result<Self, VaultRecordError> {
        let entries = expect_map(payload)?;
        Ok(Login {
            title: get_text(entries, "title")?,
            username: get_text(entries, "username")?,
            password: get_text(entries, "password")?,
            urls: {
                let arr = get_array(entries, "urls")?;
                let mut out = Vec::with_capacity(arr.len());
                for item in arr {
                    out.push(text_or_err(item, "Login.urls[*]")?);
                }
                out
            },
            notes: get_optional_text(entries, "notes")?,
        })
    }
}

/// A free-form encrypted note.
#[derive(Clone, PartialEq, Eq)]
pub struct SecureNote {
    /// Display title.
    pub title: String,
    /// Body text.
    pub body: String,
}

impl Zeroize for SecureNote {
    fn zeroize(&mut self) {
        self.title.zeroize();
        self.body.zeroize();
    }
}

impl Drop for SecureNote {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl VaultRecord for SecureNote {
    const CONTENT_TYPE: &'static str = SECURE_NOTE_V1;

    fn encode_payload(&self) -> CborValue {
        CborValue::Map(vec![
            (
                CborValue::text("title"),
                CborValue::text(self.title.clone()),
            ),
            (CborValue::text("body"), CborValue::text(self.body.clone())),
        ])
    }

    fn decode_payload(payload: &CborValue) -> Result<Self, VaultRecordError> {
        let entries = expect_map(payload)?;
        Ok(SecureNote {
            title: get_text(entries, "title")?,
            body: get_text(entries, "body")?,
        })
    }
}

/// A credit-card / payment-method record.
#[derive(Clone, PartialEq, Eq)]
pub struct Card {
    /// Display title (e.g. "Personal Visa").
    pub title: String,
    /// Cardholder name as it appears on the card.
    pub holder: String,
    /// PAN — primary account number. Sensitive.
    pub number: String,
    /// MM / YY expiration month, 1..=12.
    pub expiry_month: u8,
    /// YYYY expiration year (e.g. 2030).
    pub expiry_year: u16,
    /// CVV / CSC. Sensitive.
    pub cvv: String,
    /// Optional billing ZIP / postcode.
    pub billing_zip: Option<String>,
}

impl Zeroize for Card {
    fn zeroize(&mut self) {
        self.title.zeroize();
        self.holder.zeroize();
        self.number.zeroize();
        self.expiry_month = 0;
        self.expiry_year = 0;
        self.cvv.zeroize();
        if let Some(z) = self.billing_zip.as_mut() {
            z.zeroize();
        }
        self.billing_zip = None;
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl VaultRecord for Card {
    const CONTENT_TYPE: &'static str = CARD_V1;

    fn encode_payload(&self) -> CborValue {
        let mut entries = vec![
            (
                CborValue::text("title"),
                CborValue::text(self.title.clone()),
            ),
            (
                CborValue::text("holder"),
                CborValue::text(self.holder.clone()),
            ),
            (
                CborValue::text("number"),
                CborValue::text(self.number.clone()),
            ),
            (
                CborValue::text("month"),
                CborValue::Unsigned(self.expiry_month as u64),
            ),
            (
                CborValue::text("year"),
                CborValue::Unsigned(self.expiry_year as u64),
            ),
            (CborValue::text("cvv"), CborValue::text(self.cvv.clone())),
        ];
        if let Some(z) = &self.billing_zip {
            entries.push((CborValue::text("zip"), CborValue::text(z.clone())));
        }
        CborValue::Map(entries)
    }

    fn decode_payload(payload: &CborValue) -> Result<Self, VaultRecordError> {
        let entries = expect_map(payload)?;
        let month = get_unsigned(entries, "month")?;
        let year = get_unsigned(entries, "year")?;
        if !(1..=12).contains(&month) {
            return Err(VaultRecordError::SchemaMismatch {
                what: "Card.month not in 1..=12",
            });
        }
        Ok(Card {
            title: get_text(entries, "title")?,
            holder: get_text(entries, "holder")?,
            number: get_text(entries, "number")?,
            expiry_month: month as u8,
            expiry_year: u16::try_from(year).map_err(|_| VaultRecordError::SchemaMismatch {
                what: "Card.year out of u16",
            })?,
            cvv: get_text(entries, "cvv")?,
            billing_zip: get_optional_text(entries, "zip")?,
        })
    }
}

/// A TOTP / HOTP seed (the shared secret an authenticator app stores
/// for one account). Useful when the vault is also acting as the
/// user's authenticator.
#[derive(Clone, PartialEq, Eq)]
pub struct TotpSeed {
    /// Display label (e.g. "GitHub : ada@example.com").
    pub label: String,
    /// Issuer (e.g. "GitHub"). Optional.
    pub issuer: Option<String>,
    /// Shared-secret bytes. Sensitive.
    pub secret: Vec<u8>,
    /// HMAC algorithm — `"SHA1"`, `"SHA256"`, `"SHA512"`.
    pub algorithm: String,
    /// Number of digits in the generated code (typically 6 or 8).
    pub digits: u8,
    /// Time-step in seconds (typically 30).
    pub period: u32,
}

impl Zeroize for TotpSeed {
    fn zeroize(&mut self) {
        self.label.zeroize();
        if let Some(i) = self.issuer.as_mut() {
            i.zeroize();
        }
        self.issuer = None;
        self.secret.zeroize();
        self.algorithm.zeroize();
        self.digits = 0;
        self.period = 0;
    }
}

impl Drop for TotpSeed {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl VaultRecord for TotpSeed {
    const CONTENT_TYPE: &'static str = TOTP_SEED_V1;

    fn encode_payload(&self) -> CborValue {
        let mut entries = vec![
            (
                CborValue::text("label"),
                CborValue::text(self.label.clone()),
            ),
            (
                CborValue::text("secret"),
                CborValue::Bytes(self.secret.clone()),
            ),
            (
                CborValue::text("alg"),
                CborValue::text(self.algorithm.clone()),
            ),
            (
                CborValue::text("digits"),
                CborValue::Unsigned(self.digits as u64),
            ),
            (
                CborValue::text("period"),
                CborValue::Unsigned(self.period as u64),
            ),
        ];
        if let Some(i) = &self.issuer {
            entries.push((CborValue::text("issuer"), CborValue::text(i.clone())));
        }
        CborValue::Map(entries)
    }

    fn decode_payload(payload: &CborValue) -> Result<Self, VaultRecordError> {
        let entries = expect_map(payload)?;
        let digits = get_unsigned(entries, "digits")?;
        let period = get_unsigned(entries, "period")?;
        if !(4..=10).contains(&digits) {
            return Err(VaultRecordError::SchemaMismatch {
                what: "TotpSeed.digits not in 4..=10",
            });
        }
        Ok(TotpSeed {
            label: get_text(entries, "label")?,
            issuer: get_optional_text(entries, "issuer")?,
            secret: get_bytes(entries, "secret")?,
            algorithm: get_text(entries, "alg")?,
            digits: digits as u8,
            period: u32::try_from(period).map_err(|_| VaultRecordError::SchemaMismatch {
                what: "TotpSeed.period out of u32",
            })?,
        })
    }
}

/// An API key — the machine-secret-store equivalent of `Login`.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey {
    /// Display label.
    pub label: String,
    /// Service the key is for (e.g. `"github.com"`).
    pub service: String,
    /// The token / API key. Sensitive.
    pub token: String,
    /// Scopes / permissions assigned to this key. Free-form strings.
    pub scopes: Vec<String>,
    /// Expiry as UNIX seconds. None = no expiry.
    pub expires_at: Option<u64>,
}

impl Zeroize for ApiKey {
    fn zeroize(&mut self) {
        self.label.zeroize();
        self.service.zeroize();
        self.token.zeroize();
        for s in self.scopes.iter_mut() {
            s.zeroize();
        }
        // Drop the Vec's own backing allocation (not just clear length).
        self.scopes = Vec::new();
        self.expires_at = None;
    }
}

impl Drop for ApiKey {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl VaultRecord for ApiKey {
    const CONTENT_TYPE: &'static str = API_KEY_V1;

    fn encode_payload(&self) -> CborValue {
        let mut entries = vec![
            (
                CborValue::text("label"),
                CborValue::text(self.label.clone()),
            ),
            (
                CborValue::text("service"),
                CborValue::text(self.service.clone()),
            ),
            (
                CborValue::text("token"),
                CborValue::text(self.token.clone()),
            ),
            (
                CborValue::text("scopes"),
                CborValue::Array(
                    self.scopes
                        .iter()
                        .map(|s| CborValue::text(s.clone()))
                        .collect(),
                ),
            ),
        ];
        if let Some(e) = self.expires_at {
            entries.push((CborValue::text("exp"), CborValue::Unsigned(e)));
        }
        CborValue::Map(entries)
    }

    fn decode_payload(payload: &CborValue) -> Result<Self, VaultRecordError> {
        let entries = expect_map(payload)?;
        Ok(ApiKey {
            label: get_text(entries, "label")?,
            service: get_text(entries, "service")?,
            token: get_text(entries, "token")?,
            scopes: {
                let arr = get_array(entries, "scopes")?;
                let mut out = Vec::with_capacity(arr.len());
                for item in arr {
                    out.push(text_or_err(item, "ApiKey.scopes[*]")?);
                }
                out
            },
            expires_at: match find_entry(entries, "exp") {
                None => None,
                Some(CborValue::Unsigned(n)) => Some(*n),
                Some(_) => {
                    return Err(VaultRecordError::SchemaMismatch {
                        what: "ApiKey.exp not unsigned",
                    });
                }
            },
        })
    }
}

/// A database credential — username/password plus connection
/// metadata. Often a *dynamic* credential issued by VLT08; the
/// record schema is identical whether the credential is static or
/// dynamic.
#[derive(Clone, PartialEq, Eq)]
pub struct DatabaseCredential {
    /// Display label.
    pub label: String,
    /// e.g. `"postgres"`, `"mysql"`, `"mongodb"`.
    pub engine: String,
    /// Hostname or IP.
    pub host: String,
    /// TCP port.
    pub port: u16,
    /// Database / catalog name. Optional.
    pub database: Option<String>,
    /// Username for the credential.
    pub username: String,
    /// Password. Sensitive.
    pub password: String,
    /// Lease ID (if VLT08-issued); for static creds, None.
    pub lease_id: Option<String>,
    /// Lease expiry as UNIX seconds. None = no expiry.
    pub expires_at: Option<u64>,
}

impl Zeroize for DatabaseCredential {
    fn zeroize(&mut self) {
        self.label.zeroize();
        self.engine.zeroize();
        self.host.zeroize();
        self.port = 0;
        if let Some(d) = self.database.as_mut() {
            d.zeroize();
        }
        self.database = None;
        self.username.zeroize();
        self.password.zeroize();
        if let Some(l) = self.lease_id.as_mut() {
            l.zeroize();
        }
        self.lease_id = None;
        self.expires_at = None;
    }
}

impl Drop for DatabaseCredential {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl VaultRecord for DatabaseCredential {
    const CONTENT_TYPE: &'static str = DATABASE_CREDENTIAL_V1;

    fn encode_payload(&self) -> CborValue {
        let mut entries = vec![
            (
                CborValue::text("label"),
                CborValue::text(self.label.clone()),
            ),
            (
                CborValue::text("engine"),
                CborValue::text(self.engine.clone()),
            ),
            (CborValue::text("host"), CborValue::text(self.host.clone())),
            (
                CborValue::text("port"),
                CborValue::Unsigned(self.port as u64),
            ),
            (
                CborValue::text("username"),
                CborValue::text(self.username.clone()),
            ),
            (
                CborValue::text("password"),
                CborValue::text(self.password.clone()),
            ),
        ];
        if let Some(d) = &self.database {
            entries.push((CborValue::text("db"), CborValue::text(d.clone())));
        }
        if let Some(l) = &self.lease_id {
            entries.push((CborValue::text("lease"), CborValue::text(l.clone())));
        }
        if let Some(e) = self.expires_at {
            entries.push((CborValue::text("exp"), CborValue::Unsigned(e)));
        }
        CborValue::Map(entries)
    }

    fn decode_payload(payload: &CborValue) -> Result<Self, VaultRecordError> {
        let entries = expect_map(payload)?;
        let port = get_unsigned(entries, "port")?;
        Ok(DatabaseCredential {
            label: get_text(entries, "label")?,
            engine: get_text(entries, "engine")?,
            host: get_text(entries, "host")?,
            port: u16::try_from(port).map_err(|_| VaultRecordError::SchemaMismatch {
                what: "DatabaseCredential.port out of u16",
            })?,
            database: get_optional_text(entries, "db")?,
            username: get_text(entries, "username")?,
            password: get_text(entries, "password")?,
            lease_id: get_optional_text(entries, "lease")?,
            expires_at: match find_entry(entries, "exp") {
                None => None,
                Some(CborValue::Unsigned(n)) => Some(*n),
                Some(_) => {
                    return Err(VaultRecordError::SchemaMismatch {
                        what: "DatabaseCredential.exp not unsigned",
                    });
                }
            },
        })
    }
}

macro_rules! impl_redacted_record_debug {
    ($($record:ident),+ $(,)?) => {
        $(
            impl core::fmt::Debug for $record {
                fn fmt(
                    &self,
                    f: &mut core::fmt::Formatter<'_>,
                ) -> core::fmt::Result {
                    f.write_str(concat!(stringify!($record), "(<redacted>)"))
                }
            }
        )+
    };
}

impl_redacted_record_debug!(
    Login,
    SecureNote,
    Card,
    TotpSeed,
    ApiKey,
    DatabaseCredential
);

// ─────────────────────────────────────────────────────────────────────
// 5. Map-walking helpers
// ─────────────────────────────────────────────────────────────────────
//
// These are the small accessors `decode_payload` impls use to look
// up named fields in the decoded CBOR map. They centralise the
// "missing required field → SchemaMismatch" logic so each record
// type's decoder reads cleanly.

type Entries = [(CborValue, CborValue)];

fn expect_map(v: &CborValue) -> Result<&Entries, VaultRecordError> {
    match v {
        CborValue::Map(e) => Ok(e),
        _ => Err(VaultRecordError::SchemaMismatch {
            what: "payload not a CBOR map",
        }),
    }
}

fn find_entry<'a>(entries: &'a Entries, key: &str) -> Option<&'a CborValue> {
    for (k, v) in entries {
        if let CborValue::Text(s) = k {
            if s == key {
                return Some(v);
            }
        }
    }
    None
}

fn get_text(entries: &Entries, key: &'static str) -> Result<String, VaultRecordError> {
    match find_entry(entries, key) {
        Some(CborValue::Text(s)) => Ok(s.clone()),
        Some(_) => Err(VaultRecordError::SchemaMismatch {
            what: missing_or_wrong(key),
        }),
        None => Err(VaultRecordError::SchemaMismatch {
            what: missing_or_wrong(key),
        }),
    }
}

fn get_optional_text(
    entries: &Entries,
    key: &'static str,
) -> Result<Option<String>, VaultRecordError> {
    match find_entry(entries, key) {
        Some(CborValue::Text(s)) => Ok(Some(s.clone())),
        Some(_) => Err(VaultRecordError::SchemaMismatch {
            what: missing_or_wrong(key),
        }),
        None => Ok(None),
    }
}

fn get_array<'a>(
    entries: &'a Entries,
    key: &'static str,
) -> Result<&'a [CborValue], VaultRecordError> {
    match find_entry(entries, key) {
        Some(CborValue::Array(a)) => Ok(a.as_slice()),
        Some(_) => Err(VaultRecordError::SchemaMismatch {
            what: missing_or_wrong(key),
        }),
        None => Err(VaultRecordError::SchemaMismatch {
            what: missing_or_wrong(key),
        }),
    }
}

fn get_unsigned(entries: &Entries, key: &'static str) -> Result<u64, VaultRecordError> {
    match find_entry(entries, key) {
        Some(CborValue::Unsigned(n)) => Ok(*n),
        Some(_) => Err(VaultRecordError::SchemaMismatch {
            what: missing_or_wrong(key),
        }),
        None => Err(VaultRecordError::SchemaMismatch {
            what: missing_or_wrong(key),
        }),
    }
}

fn get_bytes(entries: &Entries, key: &'static str) -> Result<Vec<u8>, VaultRecordError> {
    match find_entry(entries, key) {
        Some(CborValue::Bytes(b)) => Ok(b.clone()),
        Some(_) => Err(VaultRecordError::SchemaMismatch {
            what: missing_or_wrong(key),
        }),
        None => Err(VaultRecordError::SchemaMismatch {
            what: missing_or_wrong(key),
        }),
    }
}

fn text_or_err(v: &CborValue, what: &'static str) -> Result<String, VaultRecordError> {
    match v {
        CborValue::Text(s) => Ok(s.clone()),
        _ => Err(VaultRecordError::SchemaMismatch { what }),
    }
}

/// Build a `&'static str` describing "field foo is missing or wrong type."
///
/// We need a static lifetime to plug into `SchemaMismatch.what`. Rust
/// can do this with a small lookup on known field names — but for
/// our handful of record types, we leak the formatted string into a
/// per-key static via a `match`. (Building a literal-only string
/// keeps the "no attacker-controlled bytes in errors" rule.)
fn missing_or_wrong(key: &'static str) -> &'static str {
    match key {
        "title" => "field 'title' missing or not text",
        "username" => "field 'username' missing or not text",
        "password" => "field 'password' missing or not text",
        "urls" => "field 'urls' missing or not array",
        "notes" => "field 'notes' wrong type (expected text)",
        "body" => "field 'body' missing or not text",
        "holder" => "field 'holder' missing or not text",
        "number" => "field 'number' missing or not text",
        "month" => "field 'month' missing or not unsigned",
        "year" => "field 'year' missing or not unsigned",
        "cvv" => "field 'cvv' missing or not text",
        "zip" => "field 'zip' wrong type (expected text)",
        "label" => "field 'label' missing or not text",
        "issuer" => "field 'issuer' wrong type (expected text)",
        "secret" => "field 'secret' missing or not bytes",
        "alg" => "field 'alg' missing or not text",
        "digits" => "field 'digits' missing or not unsigned",
        "period" => "field 'period' missing or not unsigned",
        "service" => "field 'service' missing or not text",
        "token" => "field 'token' missing or not text",
        "scopes" => "field 'scopes' missing or not array",
        "exp" => "field 'exp' wrong type (expected unsigned)",
        "engine" => "field 'engine' missing or not text",
        "host" => "field 'host' missing or not text",
        "port" => "field 'port' missing or not unsigned",
        "db" => "field 'db' wrong type (expected text)",
        "lease" => "field 'lease' wrong type (expected text)",
        _ => "required field missing or wrong type",
    }
}

// ─────────────────────────────────────────────────────────────────────
// 6. Tests
// ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests;
