//! Small, bounded receipt fragments emitted at the actual SafeX loop boundary.
//!
//! The row identity digest is independently reproducible from the fixed domain.
//! The outcome digest records observations made by this harness; it is not a
//! second semantic oracle and the verifier does not recompute those outcomes.

use coding_adventures_sha256::Sha256Hasher;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

const MAX_FRAGMENT_BYTES: usize = 256 * 1024;
const MAX_JSON_RAW_STRING_BYTES: usize = 16 * 1024;
const MAX_JSON_DECODED_STRING_BYTES: usize = 4096;
const MAX_WITNESSES: usize = 16;
const MAX_WITNESS_BYTES: usize = 4 * 1024;

pub struct FragmentBuilder {
    target_id: &'static str,
    profile_id: &'static str,
    profile_sha256: String,
    identity: Sha256Hasher,
    outcomes: Sha256Hasher,
    row_count: u64,
    counters: BTreeMap<String, u64>,
    witnesses: Vec<String>,
    witness_truncation_count: u64,
    omissions: Vec<&'static str>,
}

impl FragmentBuilder {
    pub fn new(target_id: &'static str, profile_id: &'static str, profile_sha256: String) -> Self {
        let mut identity = Sha256Hasher::new();
        let mut outcomes = Sha256Hasher::new();
        for (hasher, domain) in [
            (&mut identity, b"SAFEX12-row-identities-v1\0".as_slice()),
            (&mut outcomes, b"SAFEX12-row-outcomes-v1\0".as_slice()),
        ] {
            hasher.update(domain);
            field(hasher, target_id.as_bytes());
            field(hasher, profile_id.as_bytes());
        }
        Self {
            target_id,
            profile_id,
            profile_sha256,
            identity,
            outcomes,
            row_count: 0,
            counters: BTreeMap::new(),
            witnesses: Vec::new(),
            witness_truncation_count: 0,
            omissions: Vec::new(),
        }
    }

    /// Add a value observed in the live enumerator, never a design-time total.
    pub fn increment(&mut self, counter: &'static str, amount: u64) {
        self.increment_named(counter, amount);
    }

    pub fn increment_named(&mut self, counter: &str, amount: u64) {
        let entry = self.counters.entry(counter.to_owned()).or_default();
        *entry = entry.checked_add(amount).expect("receipt counter overflow");
    }

    /// Record one canonical identity and one fixed outcome code in live order.
    pub fn row(&mut self, identity_fields: &[&[u8]], outcome: &[u8]) {
        for part in identity_fields {
            field(&mut self.identity, part);
            field(&mut self.outcomes, part);
        }
        field(&mut self.outcomes, outcome);
        self.row_count = self
            .row_count
            .checked_add(1)
            .expect("receipt row count overflow");
    }

    pub fn witness(&mut self, text: &str) {
        if self.witnesses.len() >= MAX_WITNESSES || text.len() > MAX_WITNESS_BYTES {
            self.witness_truncation_count = self.witness_truncation_count.saturating_add(1);
            return;
        }
        self.witnesses.push(text.to_owned());
    }

    pub fn omission(&mut self, omission: &'static str) {
        self.omissions.push(omission);
    }

    pub fn row_identity_digest(&self) -> String {
        self.identity.hex_digest()
    }

    /// Snapshot the exact report that would be emitted, even when output is disabled.
    pub fn report_value(&self, loop_state: &str) -> Value {
        let counters = self
            .counters
            .iter()
            .map(|(key, value)| (key.clone(), json!(value)))
            .collect::<Map<String, Value>>();
        json!({
            "schema": "safex-target-report-v1",
            "target_id": self.target_id,
            "profile_id": self.profile_id,
            "profile_sha256": self.profile_sha256.clone(),
            "row_count": self.row_count,
            "counters": counters,
            "row_identity_digest": self.identity.hex_digest(),
            "row_identity_encoding": "length-prefixed-utf8-v1",
            "outcome_digest": self.outcomes.hex_digest(),
            "outcome_encoding": "length-prefixed-utf8-v1",
            "witnesses": self.witnesses.clone(),
            "witness_truncation_count": self.witness_truncation_count,
            "loop_state": loop_state,
            "omissions": self.omissions.clone(),
        })
    }

    pub fn finish(self, path: &Path, loop_state: &str) -> Result<(), String> {
        let Some(parent) = path.parent() else {
            return Err("fragment path has no parent".into());
        };
        if !parent.is_dir() || path.exists() {
            return Err("fragment parent is missing or output path already exists".into());
        }
        let fragment = self.report_value(loop_state);
        let bytes = serde_json::to_vec(&fragment).map_err(|error| error.to_string())?;
        if bytes.len() > MAX_FRAGMENT_BYTES {
            return Err("fragment exceeds 256 KiB cap".into());
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|error| error.to_string())?;
        file.write_all(&bytes).map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
        Ok(())
    }
}

fn field(hasher: &mut Sha256Hasher, bytes: &[u8]) {
    hasher.update(&(bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}

/// Called only when a runner gives this one test a fresh output path.
pub fn finish_from_env(builder: FragmentBuilder, loop_state: &str) {
    if let Some(path) = std::env::var_os("SAFEX12_FRAGMENT_PATH") {
        builder
            .finish(Path::new(&path), loop_state)
            .unwrap_or_else(|error| panic!("could not write SafeX fragment: {error}"));
    }
}

/// Bounded strict JSON preflight used by the runner before serde materializes a
/// receipt. It rejects duplicate object keys and caps nesting and total nodes.
pub fn strict_json_preflight(bytes: &[u8], max_bytes: usize) -> Result<(), String> {
    if bytes.len() > max_bytes {
        return Err("JSON byte cap exceeded".into());
    }
    let mut parser = BoundedJsonScanner {
        bytes,
        offset: 0,
        nodes: 0,
    };
    parser.ws();
    parser.value(0)?;
    parser.ws();
    if parser.offset != bytes.len() {
        return Err("trailing JSON bytes".into());
    }
    Ok(())
}

struct BoundedJsonScanner<'a> {
    bytes: &'a [u8],
    offset: usize,
    nodes: usize,
}

impl BoundedJsonScanner<'_> {
    fn ws(&mut self) {
        while self
            .bytes
            .get(self.offset)
            .is_some_and(u8::is_ascii_whitespace)
        {
            self.offset += 1;
        }
    }

    fn value(&mut self, depth: usize) -> Result<(), String> {
        if depth > 16 {
            return Err("JSON depth cap exceeded".into());
        }
        self.nodes += 1;
        if self.nodes > 4096 {
            return Err("JSON entry cap exceeded".into());
        }
        self.ws();
        match self.bytes.get(self.offset).copied() {
            Some(b'{') => self.object(depth + 1),
            Some(b'[') => self.array(depth + 1),
            Some(b'"') => self.string().map(|_| ()),
            Some(b't') => self.keyword(b"true"),
            Some(b'f') => self.keyword(b"false"),
            Some(b'n') => self.keyword(b"null"),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => Err("invalid JSON token".into()),
        }
    }

    fn object(&mut self, depth: usize) -> Result<(), String> {
        if depth > 16 {
            return Err("JSON depth cap exceeded".into());
        }
        self.offset += 1;
        self.ws();
        if self.take(b'}') {
            return Ok(());
        }
        let mut keys = std::collections::BTreeSet::new();
        loop {
            self.ws();
            let start = self.offset;
            let key = self.string()?;
            if key.len() > 4096 {
                return Err("JSON string cap exceeded".into());
            }
            if !keys.insert(key) {
                return Err("duplicate JSON object key".into());
            }
            self.ws();
            if !self.take(b':') {
                return Err("expected colon".into());
            }
            self.value(depth)?;
            self.ws();
            if self.take(b'}') {
                return Ok(());
            }
            if !self.take(b',') {
                return Err("expected comma".into());
            }
            if self.offset == start {
                return Err("JSON scanner made no progress".into());
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<(), String> {
        if depth > 16 {
            return Err("JSON depth cap exceeded".into());
        }
        self.offset += 1;
        self.ws();
        if self.take(b']') {
            return Ok(());
        }
        loop {
            self.value(depth)?;
            self.ws();
            if self.take(b']') {
                return Ok(());
            }
            if !self.take(b',') {
                return Err("expected comma".into());
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
        let start = self.offset;
        if !self.take(b'"') {
            return Err("expected string".into());
        }
        let mut decoded_bytes = 0usize;
        loop {
            self.check_raw_string_limit(start)?;
            let byte = self
                .bytes
                .get(self.offset)
                .copied()
                .ok_or("unterminated JSON string")?;
            match byte {
                b'"' => {
                    self.offset += 1;
                    self.check_raw_string_limit(start)?;
                    let raw = &self.bytes[start..self.offset];
                    // The lexical pass above has already bounded both raw and
                    // decoded size before serde allocates the decoded string.
                    return serde_json::from_slice(raw)
                        .map_err(|_| "invalid JSON string".to_owned());
                }
                b'\\' => {
                    self.offset += 1;
                    let escape = self
                        .bytes
                        .get(self.offset)
                        .copied()
                        .ok_or("invalid JSON escape")?;
                    self.offset += 1;
                    match escape {
                        b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => {
                            decoded_bytes = decoded_bytes
                                .checked_add(1)
                                .ok_or("JSON string length overflow")?;
                        }
                        b'u' => {
                            let first = self.hex4(start)?;
                            let decoded_len = if (0xd800..=0xdbff).contains(&first) {
                                if self.bytes.get(self.offset..self.offset + 2) != Some(b"\\u") {
                                    return Err("unpaired high surrogate in JSON string".into());
                                }
                                self.offset += 2;
                                let second = self.hex4(start)?;
                                if !(0xdc00..=0xdfff).contains(&second) {
                                    return Err("invalid low surrogate in JSON string".into());
                                }
                                4
                            } else if (0xdc00..=0xdfff).contains(&first) {
                                return Err("unpaired low surrogate in JSON string".into());
                            } else {
                                char::from_u32(first as u32)
                                    .ok_or("invalid Unicode scalar in JSON string")?
                                    .len_utf8()
                            };
                            decoded_bytes = decoded_bytes
                                .checked_add(decoded_len)
                                .ok_or("JSON string length overflow")?;
                        }
                        _ => return Err("invalid JSON escape".into()),
                    }
                }
                0..=0x1f => return Err("unescaped control byte in JSON string".into()),
                _ => {
                    self.offset += 1;
                    decoded_bytes = decoded_bytes
                        .checked_add(1)
                        .ok_or("JSON string length overflow")?;
                }
            }
            if decoded_bytes > MAX_JSON_DECODED_STRING_BYTES {
                return Err("JSON decoded string cap exceeded".into());
            }
        }
    }

    fn check_raw_string_limit(&self, start: usize) -> Result<(), String> {
        if self.offset - start > MAX_JSON_RAW_STRING_BYTES {
            Err("JSON raw string cap exceeded".into())
        } else {
            Ok(())
        }
    }

    fn hex4(&mut self, start: usize) -> Result<u16, String> {
        let mut value = 0u16;
        for _ in 0..4 {
            let byte = self
                .bytes
                .get(self.offset)
                .copied()
                .ok_or("short Unicode escape")?;
            let digit = (byte as char)
                .to_digit(16)
                .ok_or("invalid Unicode escape")? as u16;
            value = (value << 4) | digit;
            self.offset += 1;
            self.check_raw_string_limit(start)?;
        }
        Ok(value)
    }

    fn number(&mut self) -> Result<(), String> {
        let start = self.offset;
        while self
            .bytes
            .get(self.offset)
            .is_some_and(|b| matches!(b, b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'))
        {
            self.offset += 1;
        }
        if self.offset == start {
            return Err("invalid JSON number".into());
        }
        let token = std::str::from_utf8(&self.bytes[start..self.offset])
            .map_err(|_| "invalid number encoding")?;
        if token.contains(['.', 'e', 'E']) || token == "-0" {
            return Err("noncanonical JSON number".into());
        }
        let _: serde_json::Number =
            serde_json::from_str(token).map_err(|_| "invalid JSON number")?;
        Ok(())
    }

    fn keyword(&mut self, keyword: &[u8]) -> Result<(), String> {
        if self.bytes.get(self.offset..self.offset + keyword.len()) == Some(keyword) {
            self.offset += keyword.len();
            Ok(())
        } else {
            Err("invalid JSON keyword".into())
        }
    }

    fn take(&mut self, byte: u8) -> bool {
        if self.bytes.get(self.offset) == Some(&byte) {
            self.offset += 1;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_json_rejects_duplicate_keys_and_limits() {
        assert!(strict_json_preflight(br#"{"a":1,"a":2}"#, 128).is_err());
        assert!(strict_json_preflight(br#"{"a":1,"\u0061":2}"#, 128).is_err());
        assert!(strict_json_preflight(b"[[[[[[[[[[[[[[[[[0]]]]]]]]]]]]]]]]]", 128).is_err());
        assert!(strict_json_preflight(b"[0,0,0]", 3).is_err());
        assert!(strict_json_preflight(br#"{"x":"\\u0000"}"#, 128).is_ok());
        assert!(
            strict_json_preflight(
                br#"{"x":"bad
string"}"#,
                128
            )
            .is_err()
        );
        assert!(strict_json_preflight(b"[1e0]", 128).is_err());
        let ascii_at_cap = format!("\"{}\"", "a".repeat(MAX_JSON_DECODED_STRING_BYTES));
        assert!(strict_json_preflight(ascii_at_cap.as_bytes(), 16 * 1024).is_ok());
        let ascii_over_cap = format!("\"{}\"", "a".repeat(MAX_JSON_DECODED_STRING_BYTES + 1));
        assert!(strict_json_preflight(ascii_over_cap.as_bytes(), 16 * 1024).is_err());
        let escaped_at_cap = format!("\"{}\"", "\\/".repeat(MAX_JSON_DECODED_STRING_BYTES));
        assert!(strict_json_preflight(escaped_at_cap.as_bytes(), 16 * 1024).is_ok());
        let escaped_over_cap = format!("\"{}\"", "\\/".repeat(MAX_JSON_DECODED_STRING_BYTES + 1));
        assert!(strict_json_preflight(escaped_over_cap.as_bytes(), 16 * 1024).is_err());
        let escaped_raw_over_cap = format!("\"{}\"", "\\u0061".repeat(2731));
        assert_eq!(
            strict_json_preflight(escaped_raw_over_cap.as_bytes(), 32 * 1024),
            Err("JSON raw string cap exceeded".into())
        );
        assert!(strict_json_preflight(br#"["\uD83D\uDE00"]"#, 128).is_ok());
        assert!(strict_json_preflight(br#"["\uD800"]"#, 128).is_err());
        assert!(strict_json_preflight(br#"["\uDC00"]"#, 128).is_err());
    }

    #[test]
    fn row_identity_and_outcome_digests_are_separate_domains() {
        let mut a = FragmentBuilder::new("source-oracle-v1", "safex-v0", "0".repeat(64));
        a.row(&[b"row-1"], b"accepted");
        let mut b = FragmentBuilder::new("source-oracle-v1", "safex-v0", "0".repeat(64));
        b.row(&[b"row-1"], b"rejected");
        assert_eq!(a.identity.hex_digest(), b.identity.hex_digest());
        assert_ne!(a.outcomes.hex_digest(), b.outcomes.hex_digest());
    }
}
