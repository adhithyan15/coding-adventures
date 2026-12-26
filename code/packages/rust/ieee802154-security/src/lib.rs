// lib.rs -- IEEE 802.15.4 security primitives
// ================================================================
//
// This package turns parsed 802.15.4 security metadata into the pieces higher
// security layers need: CCM* nonces and encryption, outgoing frame counters,
// replay protection and key lookup. Anything that could reuse a nonce, leak a
// key or accept a stale frame is shaped to fail closed.

#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

mod counters;
pub mod hazmat;
mod replay;
mod seal;
#[cfg(feature = "testing")]
pub mod testing;

pub use counters::{
    CounterStoreError, FrameCounterStore, OutgoingFrameCounterLease, OutgoingFrameCounters,
    MAX_OUTGOING_FRAME_COUNTER,
};
pub use replay::IncomingReplayGuard;
pub use seal::{seal_frame, seal_zigbee, OutgoingHeader, SealError};

use coding_adventures_aes::aes128_encrypt_block_fixed;
use coding_adventures_ct_compare::ct_eq;
use coding_adventures_zeroize::{Zeroize, Zeroizing};
use ieee802154_core::{
    Address, AuxiliarySecurityHeader, FrameCounter, FrameType, FrameVersion, KeyIdentifier,
    MacFrame, SecurityLevel,
};
use std::collections::BTreeMap;
use std::fmt;

use hazmat::{build_ccm_star_nonce, CcmStarNonce, CcmStarOutput, NonceLayout};

pub const AES_128_KEY_LEN: usize = 16;
const AES_BLOCK_LEN: usize = 16;
const CCM_L: usize = 2;
const CCM_L_PRIME: u8 = (CCM_L as u8) - 1;

/// What a received frame's security header says. It describes input; it is not
/// a licence to send, and it cannot be cloned:
///
/// ```compile_fail,E0599
/// use ieee802154_core::{
///     Address, AuxiliarySecurityHeader, FrameCounter, KeyIdentifier, SecurityControl,
/// };
/// use ieee802154_security::security_context_from_parts;
/// let header = AuxiliarySecurityHeader {
///     security_control: SecurityControl::parse(0x05),
///     frame_counter: Some(FrameCounter::Counter32(1)),
///     key_identifier: KeyIdentifier::Implicit,
/// };
/// let context = security_context_from_parts(Address::Extended(1), &header).unwrap();
/// let copy = context.clone();
/// ```
#[derive(Debug, PartialEq, Eq)]
pub struct SecurityContext {
    source_address: u64,
    frame_counter: u32,
    security_level: SecurityLevel,
    key_identifier: NormalizedKeyIdentifier,
}

impl SecurityContext {
    pub fn source_address(&self) -> u64 {
        self.source_address
    }

    pub fn frame_counter(&self) -> u32 {
        self.frame_counter
    }

    pub fn security_level(&self) -> SecurityLevel {
        self.security_level
    }

    pub fn key_identifier(&self) -> &NormalizedKeyIdentifier {
        &self.key_identifier
    }

    /// The IEEE 802.15.4 nonce of the frame this context was read from.
    fn nonce(&self) -> CcmStarNonce {
        build_ccm_star_nonce(
            self.source_address,
            self.frame_counter,
            NonceLayout::Ieee802154 {
                security_level: self.security_level,
            },
        )
    }
}

pub fn security_context_from_parts(
    source: Address,
    header: &AuxiliarySecurityHeader,
) -> Result<SecurityContext, SecurityError> {
    let source_address = match source {
        Address::Extended(value) => value,
        Address::Short(_) => return Err(SecurityError::ExtendedSourceAddressRequired),
    };

    let frame_counter = match header.frame_counter {
        Some(FrameCounter::Counter32(value)) => value,
        Some(FrameCounter::Counter40(_)) => return Err(SecurityError::UnsupportedFrameCounterSize),
        None => return Err(SecurityError::FrameCounterRequired),
    };

    Ok(SecurityContext {
        source_address,
        frame_counter,
        security_level: header.security_control.security_level,
        key_identifier: NormalizedKeyIdentifier::from_key_identifier(header.key_identifier),
    })
}

/// A secured frame cut into the pieces CCM* consumes.
///
/// The MAC payload has a clear ("open") front part and a private rest:
///
/// ```text
/// | header | open payload | private payload | MIC |
/// \__ authenticated_data __/\ encrypted_payload /
/// ```
///
/// Without encryption the whole payload is open. An encrypted data frame has
/// no open part; a pre-2015 MAC command keeps its command identifier open.
#[derive(Debug, PartialEq, Eq)]
pub struct SecuredFrameParts {
    pub context: SecurityContext,
    pub nonce: CcmStarNonce,
    /// Header bytes followed by `open_payload`.
    pub authenticated_data: Vec<u8>,
    /// The part of the MAC payload that travels in the clear.
    pub open_payload: Vec<u8>,
    pub encrypted_payload: Vec<u8>,
    pub mic: Vec<u8>,
}

impl SecuredFrameParts {
    /// Cut up a frame exactly as it was received, without its FCS.
    ///
    /// The bytes themselves are authenticated, never a re-encoding of the
    /// parsed frame: whatever a parser does not model, an encoder cannot put
    /// back, and those bits could then be altered in flight unnoticed.
    pub fn parse(received: &[u8]) -> Result<Self, SecurityError> {
        let frame = MacFrame::parse_without_fcs(received)
            .map_err(|error| SecurityError::MalformedFrame(error.to_string()))?;
        // The payload is everything after the header.
        let header_bytes = &received[..received.len() - frame.payload.len()];
        let source = frame.source.ok_or(SecurityError::SourceAddressRequired)?;
        let header = frame
            .auxiliary_security_header
            .as_ref()
            .ok_or(SecurityError::AuxiliarySecurityHeaderRequired)?;
        reject_reserved_bits(&frame, header, header_bytes)?;
        let context = security_context_from_parts(source, header)?;
        let mic_len = context.security_level.mic_len();

        if frame.payload.len() < mic_len {
            return Err(SecurityError::PayloadShorterThanMic {
                payload_len: frame.payload.len(),
                mic_len,
            });
        }

        let encrypted_len = frame.payload.len() - mic_len;
        let (body, mic) = frame.payload.split_at(encrypted_len);
        let open_len = open_payload_len(&frame, context.security_level, body)?;
        let (open_payload, encrypted_payload) = body.split_at(open_len);
        let mut authenticated_data = header_bytes.to_vec();
        authenticated_data.extend_from_slice(open_payload);
        let (open_payload, encrypted_payload, mic) = (
            open_payload.to_vec(),
            encrypted_payload.to_vec(),
            mic.to_vec(),
        );
        let nonce = context.nonce();

        Ok(Self {
            context,
            nonce,
            authenticated_data,
            open_payload,
            encrypted_payload,
            mic,
        })
    }

    pub fn has_encrypted_payload(&self) -> bool {
        self.context.security_level.encrypts()
    }

    /// Authenticate and return the whole MAC payload (open part, then the
    /// decrypted private part). This says nothing about freshness.
    ///
    /// Levels `None` and `Enc` carry no MIC, so there is nothing to verify and
    /// they are refused with [`SecurityError::UnauthenticatedSecurityLevel`].
    pub fn decrypt_and_verify(&self, key: &Aes128Key) -> Result<Vec<u8>, SecurityError> {
        if self.context.security_level.mic_len() == 0 {
            return Err(SecurityError::UnauthenticatedSecurityLevel);
        }
        self.run_ccm_star(key)
    }

    /// Decrypt a frame at level `None` or `Enc`. **Nothing is authenticated:**
    /// header and payload may have been forged or altered by anyone. Meant for
    /// diagnostics and conformance vectors, never for application data.
    pub fn decrypt_unauthenticated(&self, key: &Aes128Key) -> Result<Vec<u8>, SecurityError> {
        if self.context.security_level.mic_len() != 0 {
            return Err(SecurityError::LevelRequiresVerification);
        }
        self.run_ccm_star(key)
    }

    fn run_ccm_star(&self, key: &Aes128Key) -> Result<Vec<u8>, SecurityError> {
        let private = Zeroizing::new(ccm_open(
            key,
            self.nonce,
            &self.authenticated_data,
            &self.encrypted_payload,
            &self.mic,
            self.context.security_level,
        )?);
        Ok([self.open_payload.as_slice(), private.as_slice()].concat())
    }
}

/// CCM* without any policy. Callers are [`seal_frame`], [`seal_zigbee`] and
/// [`hazmat`]; each is responsible for the nonce being fresh.
fn ccm_seal(
    key: &Aes128Key,
    nonce: CcmStarNonce,
    authenticated_data: &[u8],
    plaintext: &[u8],
    security_level: SecurityLevel,
) -> Result<CcmStarOutput, SecurityError> {
    let mic_len = security_level.mic_len();
    validate_mic_len(mic_len)?;

    validate_message_len(plaintext.len())?;

    let mic = if mic_len == 0 {
        Vec::new()
    } else {
        let (a, m) = ccm_inputs(authenticated_data, plaintext, security_level);
        encrypted_mic(key, nonce, &a, m, security_level, mic_len)?.to_vec()
    };

    let payload = if security_level.encrypts() {
        ctr_crypt(key, nonce, plaintext)?
    } else {
        plaintext.to_vec()
    };

    Ok(CcmStarOutput { payload, mic })
}

fn ccm_open(
    key: &Aes128Key,
    nonce: CcmStarNonce,
    authenticated_data: &[u8],
    encrypted_payload: &[u8],
    mic: &[u8],
    security_level: SecurityLevel,
) -> Result<Vec<u8>, SecurityError> {
    let mic_len = security_level.mic_len();
    validate_mic_len(mic_len)?;
    if mic.len() != mic_len {
        return Err(SecurityError::InvalidMicLength {
            expected: mic_len,
            actual: mic.len(),
        });
    }

    validate_message_len(encrypted_payload.len())?;

    // Wiped if authentication fails below; handed to the caller only after.
    let mut plaintext = Zeroizing::new(if security_level.encrypts() {
        ctr_crypt(key, nonce, encrypted_payload)?
    } else {
        encrypted_payload.to_vec()
    });

    if mic_len != 0 {
        let (a, m) = ccm_inputs(authenticated_data, &plaintext, security_level);
        let expected = encrypted_mic(key, nonce, &a, m, security_level, mic_len)?;
        if !ct_eq(&expected, mic) {
            return Err(SecurityError::AuthenticationFailed);
        }
    }

    Ok(std::mem::take(&mut *plaintext))
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum NormalizedKeyIdentifier {
    Implicit,
    KeyIndex(u8),
    KeySource4 { source: [u8; 4], index: u8 },
    KeySource8 { source: [u8; 8], index: u8 },
}

impl NormalizedKeyIdentifier {
    pub fn from_key_identifier(identifier: KeyIdentifier) -> Self {
        match identifier {
            KeyIdentifier::Implicit => Self::Implicit,
            KeyIdentifier::KeyIndex(index) => Self::KeyIndex(index),
            KeyIdentifier::KeySource4 { source, index } => Self::KeySource4 { source, index },
            KeyIdentifier::KeySource8 { source, index } => Self::KeySource8 { source, index },
        }
    }
}

/// A 128-bit secret key.
///
/// Secrets are easy to leak by accident, so this type is deliberately awkward:
///
/// * `Debug` prints `Aes128Key(..)`, never the bytes, so a key cannot reach a
///   log through `{:?}` on this or on any structure that holds it.
/// * It is neither `Copy` nor `Clone`: there is one owner, and callers borrow.
/// * The bytes are wiped when the value is dropped ([`Zeroizing`]).
/// * It has no `==`. Nothing needs to compare keys, and a derived comparison
///   would stop at the first differing byte, which leaks timing.
///
/// Wiping is best effort: moving a value can leave stale bytes behind, and the
/// array the caller passed to [`Aes128Key::new`] is the caller's to wipe.
///
/// Using a key after moving it away does not compile, because it is not `Copy`:
///
/// ```compile_fail,E0382
/// use ieee802154_security::Aes128Key;
/// let key = Aes128Key::new([0; 16]);
/// let moved = key;
/// let again = key;
/// ```
///
/// It cannot be duplicated on request either:
///
/// ```compile_fail,E0599
/// use ieee802154_security::Aes128Key;
/// let copy = Aes128Key::new([0; 16]).clone();
/// ```
///
/// Nor compared, which would leak timing:
///
/// ```compile_fail,E0369
/// use ieee802154_security::Aes128Key;
/// let same = Aes128Key::new([0; 16]) == Aes128Key::new([0; 16]);
/// ```
pub struct Aes128Key(Zeroizing<[u8; AES_128_KEY_LEN]>);

impl Aes128Key {
    pub fn new(mut bytes: [u8; AES_128_KEY_LEN]) -> Self {
        let key = Self(Zeroizing::new(bytes));
        bytes.zeroize();
        key
    }

    pub fn expose_for_crypto(&self) -> &[u8; AES_128_KEY_LEN] {
        &self.0
    }
}

impl fmt::Debug for Aes128Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Aes128Key(..)")
    }
}

#[derive(Debug, Default)]
pub struct InMemoryKeyStore {
    keys: BTreeMap<NormalizedKeyIdentifier, Aes128Key>,
}

impl InMemoryKeyStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, identifier: NormalizedKeyIdentifier, key: Aes128Key) {
        self.keys.insert(identifier, key);
    }

    /// Borrow the key; the store stays its only owner.
    pub fn lookup(
        &self,
        identifier: &NormalizedKeyIdentifier,
    ) -> Result<&Aes128Key, SecurityError> {
        self.keys
            .get(identifier)
            .ok_or(SecurityError::UnknownKeyIdentifier)
    }

    pub fn summary(&self) -> KeyStoreSummary {
        KeyStoreSummary::from_identifiers(self.keys.keys())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyStoreSummary {
    pub key_count: usize,
    pub implicit_keys: usize,
    pub key_index_keys: usize,
    pub key_source4_keys: usize,
    pub key_source8_keys: usize,
}

impl KeyStoreSummary {
    pub fn from_identifiers<'a>(
        identifiers: impl IntoIterator<Item = &'a NormalizedKeyIdentifier>,
    ) -> Self {
        let mut summary = Self::default();
        for identifier in identifiers {
            summary.key_count += 1;
            match identifier {
                NormalizedKeyIdentifier::Implicit => summary.implicit_keys += 1,
                NormalizedKeyIdentifier::KeyIndex(_) => summary.key_index_keys += 1,
                NormalizedKeyIdentifier::KeySource4 { .. } => summary.key_source4_keys += 1,
                NormalizedKeyIdentifier::KeySource8 { .. } => summary.key_source8_keys += 1,
            }
        }
        summary
    }

    pub fn has_explicit_keys(&self) -> bool {
        self.key_index_keys > 0 || self.key_source4_keys > 0 || self.key_source8_keys > 0
    }

    pub fn is_empty(&self) -> bool {
        self.key_count == 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecurityError {
    SourceAddressRequired,
    AuxiliarySecurityHeaderRequired,
    ExtendedSourceAddressRequired,
    FrameCounterRequired,
    UnsupportedFrameCounterSize,
    /// An encrypted frame whose clear payload prefix cannot be located.
    UnsupportedOpenPayload,
    /// A destination address without a destination PAN id, or the reverse.
    IncompleteDestination,
    /// A Zigbee security control field this crate will not send.
    InvalidSecurityControl,
    PayloadShorterThanMic {
        payload_len: usize,
        mic_len: usize,
    },
    UnknownKeyIdentifier,
    MalformedFrame(String),
    /// A bit that must be zero is set, or the frame version is reserved.
    ReservedBitsSet,
    InvalidMicLength {
        expected: usize,
        actual: usize,
    },
    UnsupportedMicLength(usize),
    MessageTooLong {
        len: usize,
    },
    AuthenticatedDataTooLong {
        len: usize,
    },
    AuthenticationFailed,
    /// A level with no MIC authenticates nothing.
    UnauthenticatedSecurityLevel,
    /// A frame with a MIC was handed to the unauthenticated-only call.
    LevelRequiresVerification,
    /// Weaker than the receiver's policy allows.
    SecurityLevelBelowMinimum,
    /// Authentic, but not newer than a frame already accepted.
    ReplayedFrame,
    OutgoingFrameCounterExhausted,
    /// No persisted record for this source address: see
    /// [`OutgoingFrameCounters::provision`].
    FrameCounterUnprovisioned,
    FrameCounterAlreadyProvisioned,
    /// The store lost a write or its record went backwards.
    FrameCounterStoreRegressed,
    FrameCounterStore(CounterStoreError),
}

impl fmt::Display for SecurityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SourceAddressRequired => write!(f, "source address is required"),
            Self::AuxiliarySecurityHeaderRequired => {
                write!(f, "auxiliary security header is required")
            }
            Self::ExtendedSourceAddressRequired => {
                write!(
                    f,
                    "IEEE 802.15.4 security requires an extended source address"
                )
            }
            Self::FrameCounterRequired => {
                write!(f, "frame counter is required for nonce construction")
            }
            Self::UnsupportedFrameCounterSize => {
                write!(f, "40-bit frame counters are not supported yet")
            }
            Self::UnsupportedOpenPayload => {
                write!(f, "encrypted frame type has an unsupported open payload")
            }
            Self::IncompleteDestination => {
                write!(f, "destination address and PAN id must come together")
            }
            Self::InvalidSecurityControl => write!(f, "invalid security control field"),
            Self::PayloadShorterThanMic {
                payload_len,
                mic_len,
            } => write!(
                f,
                "payload is shorter than required MIC: payload {payload_len} bytes, MIC {mic_len} bytes"
            ),
            Self::UnknownKeyIdentifier => write!(f, "unknown key identifier"),
            Self::MalformedFrame(message) => write!(f, "malformed frame: {message}"),
            Self::ReservedBitsSet => write!(f, "a reserved bit is set"),
            Self::InvalidMicLength { expected, actual } => {
                write!(f, "invalid MIC length: expected {expected}, got {actual}")
            }
            Self::UnsupportedMicLength(len) => write!(f, "unsupported MIC length: {len}"),
            Self::MessageTooLong { len } => write!(f, "message is too long for L=2 CCM*: {len}"),
            Self::AuthenticatedDataTooLong { len } => {
                write!(f, "authenticated data is too long for this encoder: {len}")
            }
            Self::AuthenticationFailed => write!(f, "authentication failed"),
            Self::UnauthenticatedSecurityLevel => {
                write!(f, "security level carries no message integrity code")
            }
            Self::LevelRequiresVerification => {
                write!(f, "this security level must be verified")
            }
            Self::SecurityLevelBelowMinimum => {
                write!(f, "security level is below the required minimum")
            }
            Self::ReplayedFrame => write!(f, "frame counter was already used"),
            Self::OutgoingFrameCounterExhausted => {
                write!(f, "outgoing frame counter space is exhausted")
            }
            Self::FrameCounterUnprovisioned => {
                write!(f, "no outgoing frame counter record for this source")
            }
            Self::FrameCounterAlreadyProvisioned => {
                write!(f, "outgoing frame counter record already exists")
            }
            Self::FrameCounterStoreRegressed => {
                write!(f, "outgoing frame counter record went backwards")
            }
            Self::FrameCounterStore(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SecurityError {}

fn security_level_bits(security_level: SecurityLevel) -> u8 {
    match security_level {
        SecurityLevel::None => 0,
        SecurityLevel::Mic32 => 1,
        SecurityLevel::Mic64 => 2,
        SecurityLevel::Mic128 => 3,
        SecurityLevel::Enc => 4,
        SecurityLevel::EncMic32 => 5,
        SecurityLevel::EncMic64 => 6,
        SecurityLevel::EncMic128 => 7,
    }
}

/// CCM*'s two inputs. When a level does not encrypt, the standard moves the
/// message into the authenticated data `a` and leaves the message `m` empty,
/// which changes the length encoded in the first CBC-MAC block.
fn ccm_inputs<'m>(
    authenticated_data: &[u8],
    message: &'m [u8],
    security_level: SecurityLevel,
) -> (Zeroizing<Vec<u8>>, &'m [u8]) {
    let (a, m): (Vec<u8>, &'m [u8]) = if security_level.encrypts() {
        (authenticated_data.to_vec(), message)
    } else {
        ([authenticated_data, message].concat(), &[])
    };
    (Zeroizing::new(a), m)
}

/// Refuse what CCM* cannot encode, from lengths alone, so that a sender can
/// check before it commits a counter. `header_len` counts everything sent in
/// the clear before `message_len` bytes; without encryption the message is
/// authenticated data too.
fn validate_lengths(
    header_len: usize,
    message_len: usize,
    security_level: SecurityLevel,
) -> Result<(), SecurityError> {
    validate_message_len(message_len)?;
    let authenticated_len = if security_level.encrypts() {
        header_len
    } else {
        header_len.saturating_add(message_len)
    };
    validate_authenticated_len(authenticated_len)
}

/// The two-byte length encoding of authenticated data stops short of `0xff00`.
fn validate_authenticated_len(len: usize) -> Result<(), SecurityError> {
    if len >= 0xff00 {
        return Err(SecurityError::AuthenticatedDataTooLong { len });
    }
    Ok(())
}

/// With L = 2 the message length, and the CTR block counter, are 16 bits.
fn validate_message_len(len: usize) -> Result<(), SecurityError> {
    if len > u16::MAX as usize {
        return Err(SecurityError::MessageTooLong { len });
    }
    Ok(())
}

/// How many leading payload bytes stay in the clear.
///
/// Beacons, 2015 MAC commands and frames with information elements have
/// variable-length clear parts that the parser does not separate yet, so
/// encrypted ones are refused.
fn open_payload_len(
    frame: &MacFrame,
    security_level: SecurityLevel,
    body: &[u8],
) -> Result<usize, SecurityError> {
    if !security_level.encrypts() {
        return Ok(body.len());
    }
    if frame.frame_control.information_elements_present {
        return Err(SecurityError::UnsupportedOpenPayload);
    }
    match (
        frame.frame_control.frame_type,
        frame.frame_control.frame_version,
    ) {
        (FrameType::Data, _) => Ok(0),
        (FrameType::MacCommand, FrameVersion::Ieee8021542003 | FrameVersion::Ieee8021542006)
            if !body.is_empty() =>
        {
            Ok(1)
        }
        _ => Err(SecurityError::UnsupportedOpenPayload),
    }
}

/// Refuse bits the standard requires to be zero. Ignoring one would let two
/// different frames mean the same thing.
///
/// ```text
/// frame control      bit 7        always reserved
///                    bits 8, 9    reserved before 802.15.4-2015
/// security control   bit 7        always reserved
///                    bits 5, 6    reserved before 802.15.4-2015
/// ```
fn reject_reserved_bits(
    frame: &MacFrame,
    security_header: &AuxiliarySecurityHeader,
    header_bytes: &[u8],
) -> Result<(), SecurityError> {
    let (frame_reserved, security_reserved) = match frame.frame_control.frame_version {
        FrameVersion::Ieee8021542003 | FrameVersion::Ieee8021542006 => (0x0380, 0xe0),
        FrameVersion::Ieee8021542015 => (0x0080, 0x80),
        FrameVersion::Reserved => return Err(SecurityError::ReservedBitsSet),
    };
    // The auxiliary security header is the last thing in the header.
    let counter_len = match security_header.frame_counter {
        Some(FrameCounter::Counter32(_)) => 4,
        Some(FrameCounter::Counter40(_)) => 5,
        None => 0,
    };
    let key_identifier_len = match security_header.key_identifier {
        KeyIdentifier::Implicit => 0,
        KeyIdentifier::KeyIndex(_) => 1,
        KeyIdentifier::KeySource4 { .. } => 5,
        KeyIdentifier::KeySource8 { .. } => 9,
    };
    let frame_control = u16::from_le_bytes([header_bytes[0], header_bytes[1]]);
    let security_control = header_bytes[header_bytes.len() - 1 - counter_len - key_identifier_len];
    if frame_control & frame_reserved != 0 || security_control & security_reserved != 0 {
        return Err(SecurityError::ReservedBitsSet);
    }
    Ok(())
}

/// The one door from this crate into AES. It takes the fixed-work entry point
/// (no secret-indexed table lookups, no allocation) and wipes its output when
/// the caller is done with it: keystream and CBC-MAC state are secrets too.
fn encrypt_secret_block(
    key: &Aes128Key,
    block: &[u8; AES_BLOCK_LEN],
) -> Zeroizing<[u8; AES_BLOCK_LEN]> {
    let mut output = Zeroizing::new([0u8; AES_BLOCK_LEN]);
    aes128_encrypt_block_fixed(block, key.expose_for_crypto(), &mut output);
    output
}

fn encrypted_mic(
    key: &Aes128Key,
    nonce: CcmStarNonce,
    authenticated_data: &[u8],
    plaintext: &[u8],
    security_level: SecurityLevel,
    mic_len: usize,
) -> Result<Zeroizing<Vec<u8>>, SecurityError> {
    let tag = cbc_mac(
        key,
        nonce,
        authenticated_data,
        plaintext,
        security_level,
        mic_len,
    )?;
    let s0 = encrypt_secret_block(key, &counter_block(nonce, 0));
    Ok(Zeroizing::new(
        tag.iter()
            .zip(s0.iter())
            .map(|(tag_byte, stream_byte)| tag_byte ^ stream_byte)
            .collect(),
    ))
}

fn cbc_mac(
    key: &Aes128Key,
    nonce: CcmStarNonce,
    authenticated_data: &[u8],
    plaintext: &[u8],
    security_level: SecurityLevel,
    mic_len: usize,
) -> Result<Zeroizing<Vec<u8>>, SecurityError> {
    let input = ccm_mac_input(
        nonce,
        authenticated_data,
        plaintext,
        security_level,
        mic_len,
    )?;

    let mut x = Zeroizing::new([0u8; AES_BLOCK_LEN]);
    for chunk in input.as_chunks::<AES_BLOCK_LEN>().0 {
        let mut xored = Zeroizing::new(*x);
        for (byte, input_byte) in xored.iter_mut().zip(chunk) {
            *byte ^= input_byte;
        }
        x = encrypt_secret_block(key, &xored);
    }

    Ok(Zeroizing::new(x[..mic_len].to_vec()))
}

/// Everything CBC-MAC reads, as one wiped buffer of whole blocks:
/// `B0 | L(a) a, zero padded | m, zero padded`. It holds plaintext, so it is
/// sized up front: growing it would leave unwiped copies behind.
fn ccm_mac_input(
    nonce: CcmStarNonce,
    authenticated_data: &[u8],
    plaintext: &[u8],
    security_level: SecurityLevel,
    mic_len: usize,
) -> Result<Zeroizing<Vec<u8>>, SecurityError> {
    if plaintext.len() > u16::MAX as usize {
        return Err(SecurityError::MessageTooLong {
            len: plaintext.len(),
        });
    }
    let b0 = b0_block(
        nonce,
        !authenticated_data.is_empty(),
        plaintext.len(),
        security_level,
        mic_len,
    )?;
    let encoded = if authenticated_data.is_empty() {
        Vec::new()
    } else {
        encode_authenticated_data(authenticated_data)?
    };
    let padded = |len: usize| len.div_ceil(AES_BLOCK_LEN) * AES_BLOCK_LEN;
    let a_end = AES_BLOCK_LEN + padded(encoded.len());
    let mut input = Zeroizing::new(vec![0u8; a_end + padded(plaintext.len())]);
    input[..AES_BLOCK_LEN].copy_from_slice(&b0);
    input[AES_BLOCK_LEN..AES_BLOCK_LEN + encoded.len()].copy_from_slice(&encoded);
    input[a_end..a_end + plaintext.len()].copy_from_slice(plaintext);
    Ok(input)
}

fn b0_block(
    nonce: CcmStarNonce,
    has_authenticated_data: bool,
    message_len: usize,
    security_level: SecurityLevel,
    mic_len: usize,
) -> Result<[u8; AES_BLOCK_LEN], SecurityError> {
    if message_len > u16::MAX as usize {
        return Err(SecurityError::MessageTooLong { len: message_len });
    }

    let mut block = [0u8; AES_BLOCK_LEN];
    block[0] = b0_flags(has_authenticated_data, security_level, mic_len)?;
    block[1..14].copy_from_slice(nonce.as_bytes());
    block[14..16].copy_from_slice(&(message_len as u16).to_be_bytes());
    Ok(block)
}

fn b0_flags(
    has_authenticated_data: bool,
    security_level: SecurityLevel,
    mic_len: usize,
) -> Result<u8, SecurityError> {
    validate_mic_len(mic_len)?;
    let adata = if has_authenticated_data { 0x40 } else { 0x00 };
    let mic_bits = if mic_len == 0 {
        0
    } else {
        (((mic_len - 2) / 2) as u8) << 3
    };
    Ok(adata | mic_bits | CCM_L_PRIME | ccm_star_auth_only_bit(security_level))
}

fn ccm_star_auth_only_bit(_security_level: SecurityLevel) -> u8 {
    0
}

fn encode_authenticated_data(authenticated_data: &[u8]) -> Result<Vec<u8>, SecurityError> {
    validate_authenticated_len(authenticated_data.len())?;

    let mut encoded = Vec::with_capacity(2 + authenticated_data.len());
    encoded.extend_from_slice(&(authenticated_data.len() as u16).to_be_bytes());
    encoded.extend_from_slice(authenticated_data);
    Ok(encoded)
}

fn ctr_crypt(key: &Aes128Key, nonce: CcmStarNonce, input: &[u8]) -> Result<Vec<u8>, SecurityError> {
    let mut output = Vec::with_capacity(input.len());
    for (block_index, chunk) in input.chunks(AES_BLOCK_LEN).enumerate() {
        let counter = (block_index + 1) as u16;
        let stream = encrypt_secret_block(key, &counter_block(nonce, counter));
        for (i, byte) in chunk.iter().enumerate() {
            output.push(byte ^ stream[i]);
        }
    }
    Ok(output)
}

fn counter_block(nonce: CcmStarNonce, counter: u16) -> [u8; AES_BLOCK_LEN] {
    let mut block = [0u8; AES_BLOCK_LEN];
    block[0] = CCM_L_PRIME;
    block[1..14].copy_from_slice(nonce.as_bytes());
    block[14..16].copy_from_slice(&counter.to_be_bytes());
    block
}

fn validate_mic_len(mic_len: usize) -> Result<(), SecurityError> {
    match mic_len {
        0 | 4 | 8 | 16 => Ok(()),
        other => Err(SecurityError::UnsupportedMicLength(other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hazmat::{ccm_star_decrypt, ccm_star_encrypt, CCM_STAR_NONCE_LEN};
    use ieee802154_core::{AddressMode, FrameControl, KeyIdentifierMode, SecurityControl};

    fn secured_header() -> AuxiliarySecurityHeader {
        AuxiliarySecurityHeader {
            security_control: SecurityControl {
                security_level: SecurityLevel::EncMic32,
                key_identifier_mode: KeyIdentifierMode::KeyIndex,
                frame_counter_suppression: false,
                frame_counter_size_5: false,
            },
            frame_counter: Some(FrameCounter::Counter32(0x0102_0304)),
            key_identifier: KeyIdentifier::KeyIndex(2),
        }
    }

    #[test]
    fn builds_ccm_star_nonce() {
        let nonce = build_ccm_star_nonce(
            0x8877_6655_4433_2211,
            0xaabb_ccdd,
            NonceLayout::Ieee802154 {
                security_level: SecurityLevel::EncMic64,
            },
        );

        assert_eq!(
            nonce.as_bytes(),
            &[0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11, 0xaa, 0xbb, 0xcc, 0xdd, 0x06,]
        );
    }

    #[test]
    fn builds_context_from_extended_source_and_aux_header() {
        let context = security_context_from_parts(
            Address::Extended(0x8877_6655_4433_2211),
            &secured_header(),
        )
        .unwrap();

        assert_eq!(context.source_address(), 0x8877_6655_4433_2211);
        assert_eq!(context.frame_counter(), 0x0102_0304);
        assert_eq!(context.security_level(), SecurityLevel::EncMic32);
        assert_eq!(
            context.key_identifier(),
            &NormalizedKeyIdentifier::KeyIndex(2)
        );
    }

    #[test]
    fn rejects_short_source_for_nonce_context() {
        assert_eq!(
            security_context_from_parts(Address::Short(0x1234), &secured_header()),
            Err(SecurityError::ExtendedSourceAddressRequired)
        );
    }

    #[test]
    fn rejects_40_bit_frame_counter_until_supported() {
        let mut header = secured_header();
        header.frame_counter = Some(FrameCounter::Counter40(0x0001_0203_0405));

        assert_eq!(
            security_context_from_parts(Address::Extended(1), &header),
            Err(SecurityError::UnsupportedFrameCounterSize)
        );
    }

    #[test]
    fn in_memory_key_store_round_trips_keys() {
        let identifier = NormalizedKeyIdentifier::KeySource4 {
            source: [1, 2, 3, 4],
            index: 7,
        };
        let key = Aes128Key::new([0x42; AES_128_KEY_LEN]);
        let mut store = InMemoryKeyStore::new();
        store.insert(identifier.clone(), key);

        assert_eq!(
            store.lookup(&identifier).unwrap().expose_for_crypto(),
            &[0x42; AES_128_KEY_LEN]
        );
        assert!(matches!(
            store.lookup(&NormalizedKeyIdentifier::Implicit),
            Err(SecurityError::UnknownKeyIdentifier)
        ));
    }

    #[test]
    fn key_store_summary_counts_identifier_families_without_exposing_keys() {
        let mut store = InMemoryKeyStore::new();
        store.insert(
            NormalizedKeyIdentifier::Implicit,
            Aes128Key::new([0x11; 16]),
        );
        store.insert(
            NormalizedKeyIdentifier::KeyIndex(3),
            Aes128Key::new([0x22; 16]),
        );
        store.insert(
            NormalizedKeyIdentifier::KeySource8 {
                source: [1, 2, 3, 4, 5, 6, 7, 8],
                index: 9,
            },
            Aes128Key::new([0x33; 16]),
        );

        let summary = store.summary();

        assert_eq!(
            summary,
            KeyStoreSummary {
                key_count: 3,
                implicit_keys: 1,
                key_index_keys: 1,
                key_source4_keys: 0,
                key_source8_keys: 1,
            }
        );
        assert!(summary.has_explicit_keys());
        assert!(!summary.is_empty());
    }

    #[test]
    fn extracts_secured_frame_parts_with_encrypted_payload_and_mic() {
        let frame = MacFrame {
            frame_control: FrameControl {
                frame_type: FrameType::Data,
                security_enabled: true,
                frame_pending: false,
                ack_request: false,
                pan_id_compression: true,
                sequence_number_suppression: false,
                information_elements_present: false,
                destination_address_mode: AddressMode::Short,
                frame_version: FrameVersion::Ieee8021542006,
                source_address_mode: AddressMode::Extended,
            },
            sequence_number: Some(0x7a),
            destination_pan_id: Some(0x1234),
            destination: Some(Address::Short(0x5678)),
            source_pan_id: Some(0x1234),
            source: Some(Address::Extended(0x8877_6655_4433_2211)),
            auxiliary_security_header: Some(secured_header()),
            payload: vec![0xaa, 0xbb, 0xcc, 0xdd, 0x10, 0x11, 0x12, 0x13],
            fcs: None,
        };

        let parts = SecuredFrameParts::parse(&frame.encode().unwrap()).unwrap();

        assert!(parts.has_encrypted_payload());
        assert_eq!(parts.context.source_address(), 0x8877_6655_4433_2211);
        assert_eq!(parts.encrypted_payload, vec![0xaa, 0xbb, 0xcc, 0xdd]);
        assert_eq!(parts.mic, vec![0x10, 0x11, 0x12, 0x13]);
        assert_eq!(
            parts.nonce.as_bytes(),
            &[0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11, 0x01, 0x02, 0x03, 0x04, 0x05,]
        );
        assert_eq!(
            parts.authenticated_data,
            vec![
                0x49, 0xd8, // frame control
                0x7a, // sequence number
                0x34, 0x12, // destination PAN id
                0x78, 0x56, // destination short address
                0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, // source extended address
                0x0d, // security control
                0x04, 0x03, 0x02, 0x01, // frame counter
                0x02, // key index
            ]
        );
    }

    #[test]
    fn mic_only_frame_has_authenticated_payload_and_empty_encrypted_payload() {
        let mut header = secured_header();
        header.security_control.security_level = SecurityLevel::Mic64;
        let frame = MacFrame {
            frame_control: FrameControl {
                frame_type: FrameType::Data,
                security_enabled: true,
                frame_pending: false,
                ack_request: false,
                pan_id_compression: true,
                sequence_number_suppression: false,
                information_elements_present: false,
                destination_address_mode: AddressMode::Short,
                frame_version: FrameVersion::Ieee8021542006,
                source_address_mode: AddressMode::Extended,
            },
            sequence_number: Some(1),
            destination_pan_id: Some(0x1234),
            destination: Some(Address::Short(0x5678)),
            source_pan_id: Some(0x1234),
            source: Some(Address::Extended(0x8877_6655_4433_2211)),
            auxiliary_security_header: Some(header),
            payload: vec![0, 1, 2, 3, 4, 5, 6, 7],
            fcs: None,
        };

        let parts = SecuredFrameParts::parse(&frame.encode().unwrap()).unwrap();

        assert!(!parts.has_encrypted_payload());
        assert!(parts.encrypted_payload.is_empty());
        assert_eq!(parts.mic, vec![0, 1, 2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn rejects_payload_shorter_than_mic() {
        let mut frame = MacFrame {
            frame_control: FrameControl {
                frame_type: FrameType::Data,
                security_enabled: true,
                frame_pending: false,
                ack_request: false,
                pan_id_compression: true,
                sequence_number_suppression: false,
                information_elements_present: false,
                destination_address_mode: AddressMode::Short,
                frame_version: FrameVersion::Ieee8021542006,
                source_address_mode: AddressMode::Extended,
            },
            sequence_number: Some(1),
            destination_pan_id: Some(0x1234),
            destination: Some(Address::Short(0x5678)),
            source_pan_id: Some(0x1234),
            source: Some(Address::Extended(0x8877_6655_4433_2211)),
            auxiliary_security_header: Some(secured_header()),
            payload: vec![1, 2, 3],
            fcs: None,
        };
        frame
            .auxiliary_security_header
            .as_mut()
            .unwrap()
            .security_control
            .security_level = SecurityLevel::EncMic32;

        assert_eq!(
            SecuredFrameParts::parse(&frame.encode().unwrap()),
            Err(SecurityError::PayloadShorterThanMic {
                payload_len: 3,
                mic_len: 4,
            })
        );
    }

    #[test]
    fn ccm_star_encrypts_rfc3610_packet_vector_1() {
        let key = Aes128Key::new([
            0xc0, 0xc1, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xcb, 0xcc, 0xcd,
            0xce, 0xcf,
        ]);
        let nonce = CcmStarNonce::new([
            0x00, 0x00, 0x00, 0x03, 0x02, 0x01, 0x00, 0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5,
        ]);
        let authenticated_data = [0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07];
        let plaintext = [
            0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15,
            0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e,
        ];

        let output = ccm_star_encrypt(
            &key,
            nonce,
            &authenticated_data,
            &plaintext,
            SecurityLevel::EncMic64,
        )
        .unwrap();

        assert_eq!(
            output.payload,
            vec![
                0x58, 0x8c, 0x97, 0x9a, 0x61, 0xc6, 0x63, 0xd2, 0xf0, 0x66, 0xd0, 0xc2, 0xc0, 0xf9,
                0x89, 0x80, 0x6d, 0x5f, 0x6b, 0x61, 0xda, 0xc3, 0x84,
            ]
        );
        assert_eq!(
            output.mic,
            vec![0x17, 0xe8, 0xd1, 0x2c, 0xfd, 0xf9, 0x26, 0xe0]
        );
    }

    #[test]
    fn ccm_star_decrypts_rfc3610_packet_vector_1() {
        let key = Aes128Key::new([
            0xc0, 0xc1, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xcb, 0xcc, 0xcd,
            0xce, 0xcf,
        ]);
        let nonce = CcmStarNonce::new([
            0x00, 0x00, 0x00, 0x03, 0x02, 0x01, 0x00, 0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5,
        ]);
        let authenticated_data = [0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07];
        let ciphertext = [
            0x58, 0x8c, 0x97, 0x9a, 0x61, 0xc6, 0x63, 0xd2, 0xf0, 0x66, 0xd0, 0xc2, 0xc0, 0xf9,
            0x89, 0x80, 0x6d, 0x5f, 0x6b, 0x61, 0xda, 0xc3, 0x84,
        ];
        let mic = [0x17, 0xe8, 0xd1, 0x2c, 0xfd, 0xf9, 0x26, 0xe0];

        let plaintext = ccm_star_decrypt(
            &key,
            nonce,
            &authenticated_data,
            &ciphertext,
            &mic,
            SecurityLevel::EncMic64,
        )
        .unwrap();

        assert_eq!(
            plaintext,
            vec![
                0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15,
                0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e,
            ]
        );
    }

    /// Wiping cannot be observed from a test, so pin the types that do it.
    /// This stops compiling if an intermediate goes back to a plain `Vec`.
    #[test]
    fn secret_intermediates_wipe_themselves() {
        let key = Aes128Key::new([0; AES_128_KEY_LEN]);
        let nonce = CcmStarNonce::new([0; CCM_STAR_NONCE_LEN]);
        let level = SecurityLevel::EncMic32;
        let blocks: Zeroizing<Vec<u8>> = ccm_mac_input(nonce, b"a", b"m", level, 4).unwrap();
        assert_eq!(blocks.len(), 3 * AES_BLOCK_LEN);
        let _tag: Zeroizing<Vec<u8>> = cbc_mac(&key, nonce, b"a", b"m", level, 4).unwrap();
        let _mic: Zeroizing<Vec<u8>> = encrypted_mic(&key, nonce, b"a", b"m", level, 4).unwrap();
        let _a: Zeroizing<Vec<u8>> = ccm_inputs(b"a", b"m", level).0;
    }

    #[test]
    fn ccm_star_rejects_modified_mic() {
        let key = Aes128Key::new([0; AES_128_KEY_LEN]);
        let nonce = CcmStarNonce::new([0; CCM_STAR_NONCE_LEN]);
        let encrypted =
            ccm_star_encrypt(&key, nonce, b"header", b"payload", SecurityLevel::EncMic32).unwrap();
        let mut bad_mic = encrypted.mic.clone();
        bad_mic[0] ^= 0x01;

        assert_eq!(
            ccm_star_decrypt(
                &key,
                nonce,
                b"header",
                &encrypted.payload,
                &bad_mic,
                SecurityLevel::EncMic32,
            ),
            Err(SecurityError::AuthenticationFailed)
        );
    }
}
