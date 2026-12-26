//! The send paths. Each spends one [`OutgoingFrameCounterLease`].
//!
//! The nonce is made of the source address and the frame counter, so both come
//! from the lease, and the same values are written into the frame that leaves.
//! The lease is taken by value and cannot be cloned, so a second frame under
//! the same nonce does not compile:
//!
//! ```text
//! reserve_next ──► lease ──(moved)──► seal_* ──► bytes on air
//!                                        └─ counter used exactly once
//! ```
//!
//! A request that can be refused is refused before the lease is spent, and the
//! lease comes back in [`SealError::unspent`]. Once the counter has been used
//! it is gone, whatever happens next.

use crate::hazmat::{build_ccm_star_nonce, NonceLayout};
use crate::{
    ccm_seal, open_payload_len, validate_lengths, Aes128Key, OutgoingFrameCounterLease,
    SecurityError,
};
use ieee802154_core::{
    Address, AddressMode, AuxiliarySecurityHeader, FrameControl, FrameCounter, FrameType,
    FrameVersion, KeyIdentifier, MacFrame, SecurityControl, SecurityLevel,
};

/// Why nothing was sealed.
#[derive(Debug, PartialEq, Eq)]
pub struct SealError {
    pub error: SecurityError,
    /// The lease, if its counter was never used. It may be spent on a
    /// corrected request.
    pub unspent: Option<OutgoingFrameCounterLease>,
}

impl SealError {
    fn refused(error: SecurityError, lease: OutgoingFrameCounterLease) -> Self {
        Self {
            error,
            unspent: Some(lease),
        }
    }

    /// For failures after the counter was taken.
    fn spent(error: SecurityError) -> Self {
        Self {
            error,
            unspent: None,
        }
    }
}

impl std::fmt::Display for SealError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.error.fmt(f)
    }
}

impl std::error::Error for SealError {}

/// The parts of an IEEE 802.15.4-2006 header the sender chooses. The extended
/// source address and the frame counter are not among them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingHeader {
    pub frame_type: FrameType,
    pub frame_pending: bool,
    pub ack_request: bool,
    pub pan_id_compression: bool,
    pub sequence_number: u8,
    pub destination_pan_id: Option<u16>,
    pub destination: Option<Address>,
    pub source_pan_id: Option<u16>,
    pub key_identifier: KeyIdentifier,
}

/// Build a secured data, MAC command or beacon frame, without FCS.
///
/// `payload` is the whole MAC payload. A command's identifier stays in the
/// clear. Levels without a MIC are refused: receivers cannot accept them.
pub fn seal_frame(
    lease: OutgoingFrameCounterLease,
    header: &OutgoingHeader,
    level: SecurityLevel,
    payload: &[u8],
    key: &Aes128Key,
) -> Result<Vec<u8>, SealError> {
    // Everything that can be refused is checked on a draft with placeholder
    // source and counter, while the lease is still whole.
    if let Err(error) = check_frame(header, level, payload) {
        return Err(SealError::refused(error, lease));
    }
    let (source_address, frame_counter) = lease.spend();
    seal_checked_frame(source_address, frame_counter, header, level, payload, key)
        .map_err(SealError::spent)
}

/// Refuse what a receiver could not open.
fn check_frame(
    header: &OutgoingHeader,
    level: SecurityLevel,
    payload: &[u8],
) -> Result<(), SecurityError> {
    if level.mic_len() == 0 {
        return Err(SecurityError::UnauthenticatedSecurityLevel);
    }
    if !matches!(
        header.frame_type,
        FrameType::Data | FrameType::MacCommand | FrameType::Beacon
    ) {
        return Err(SecurityError::UnsupportedOpenPayload);
    }
    // The encoder writes a PAN id only next to an address, but a parser is
    // told what follows by the address mode alone.
    if header.destination.is_some() != header.destination_pan_id.is_some() {
        return Err(SecurityError::IncompleteDestination);
    }
    let draft = draft_frame(0, 0, header, level);
    let header_len = encode(&draft)?.len();
    let open_len = open_payload_len(&draft, level, payload)?;
    validate_lengths(header_len + open_len, payload.len() - open_len, level)
}

fn encode(frame: &MacFrame) -> Result<Vec<u8>, SecurityError> {
    frame
        .encode()
        .map_err(|error| SecurityError::MalformedFrame(error.to_string()))
}

/// The frame without its payload.
fn draft_frame(
    source_address: u64,
    frame_counter: u32,
    header: &OutgoingHeader,
    level: SecurityLevel,
) -> MacFrame {
    let mode = |address: Option<Address>| match address {
        None => AddressMode::None,
        Some(Address::Short(_)) => AddressMode::Short,
        Some(Address::Extended(_)) => AddressMode::Extended,
    };
    MacFrame {
        frame_control: FrameControl {
            frame_type: header.frame_type,
            security_enabled: true,
            frame_pending: header.frame_pending,
            ack_request: header.ack_request,
            pan_id_compression: header.pan_id_compression,
            sequence_number_suppression: false,
            information_elements_present: false,
            destination_address_mode: mode(header.destination),
            frame_version: FrameVersion::Ieee8021542006,
            source_address_mode: AddressMode::Extended,
        },
        sequence_number: Some(header.sequence_number),
        destination_pan_id: header.destination_pan_id,
        destination: header.destination,
        source_pan_id: header.source_pan_id,
        source: Some(Address::Extended(source_address)),
        auxiliary_security_header: Some(AuxiliarySecurityHeader {
            security_control: SecurityControl {
                security_level: level,
                key_identifier_mode: header.key_identifier.mode(),
                frame_counter_suppression: false,
                frame_counter_size_5: false,
            },
            frame_counter: Some(FrameCounter::Counter32(frame_counter)),
            key_identifier: header.key_identifier,
        }),
        payload: Vec::new(),
        fcs: None,
    }
}

fn seal_checked_frame(
    source_address: u64,
    frame_counter: u32,
    header: &OutgoingHeader,
    level: SecurityLevel,
    payload: &[u8],
    key: &Aes128Key,
) -> Result<Vec<u8>, SecurityError> {
    let frame = draft_frame(source_address, frame_counter, header, level);
    let mut bytes = encode(&frame)?;
    let open_len = open_payload_len(&frame, level, payload)?;
    let (open, private) = payload.split_at(open_len);
    bytes.extend_from_slice(open);
    let nonce = build_ccm_star_nonce(
        source_address,
        frame_counter,
        NonceLayout::Ieee802154 {
            security_level: level,
        },
    );
    let sealed = ccm_seal(key, nonce, &bytes, private, level)?;
    bytes.extend(sealed.payload);
    bytes.extend(sealed.mic);
    Ok(bytes)
}

/// Security control bits, Zigbee layout.
const LEVEL_MASK: u8 = 0x07;
const KEY_IDENTIFIER_MASK: u8 = 0x18;
const NETWORK_KEY: u8 = 0x08;
const EXTENDED_NONCE: u8 = 0x20;
const RESERVED_MASK: u8 = 0xc0;

/// Secure a Zigbee network or application-support frame.
///
/// `security_control` carries the real security level, the key identifier and
/// the extended-nonce bit, which must be set so the source travels with the
/// frame. `key_sequence` is given exactly when the key is a network key. The
/// result is:
///
/// ```text
/// header | control (level bits zero) | counter | source | [key seq] | data | MIC
/// ```
pub fn seal_zigbee(
    lease: OutgoingFrameCounterLease,
    security_control: u8,
    header: &[u8],
    key_sequence: Option<u8>,
    payload: &[u8],
    key: &Aes128Key,
) -> Result<Vec<u8>, SealError> {
    let checked = check_zigbee(security_control, header.len(), key_sequence, payload.len());
    let level = match checked {
        Ok(level) => level,
        Err(error) => return Err(SealError::refused(error, lease)),
    };
    let (source_address, frame_counter) = lease.spend();

    // What is authenticated carries the real level; what is sent does not.
    let mut bytes = header.to_vec();
    let control_at = bytes.len();
    bytes.push(security_control);
    bytes.extend_from_slice(&frame_counter.to_le_bytes());
    bytes.extend_from_slice(&source_address.to_le_bytes());
    bytes.extend(key_sequence);

    let nonce = build_ccm_star_nonce(
        source_address,
        frame_counter,
        NonceLayout::Zigbee { security_control },
    );
    let sealed = ccm_seal(key, nonce, &bytes, payload, level).map_err(SealError::spent)?;
    bytes[control_at] &= !LEVEL_MASK;
    bytes.extend(sealed.payload);
    bytes.extend(sealed.mic);
    Ok(bytes)
}

/// Control byte, frame counter and extended source address.
const ZIGBEE_AUX_LEN: usize = 1 + 4 + 8;

fn check_zigbee(
    security_control: u8,
    header_len: usize,
    key_sequence: Option<u8>,
    payload_len: usize,
) -> Result<SecurityLevel, SecurityError> {
    let level = match security_control & LEVEL_MASK {
        1 => SecurityLevel::Mic32,
        2 => SecurityLevel::Mic64,
        3 => SecurityLevel::Mic128,
        5 => SecurityLevel::EncMic32,
        6 => SecurityLevel::EncMic64,
        7 => SecurityLevel::EncMic128,
        _ => return Err(SecurityError::UnauthenticatedSecurityLevel),
    };
    let network_key = security_control & KEY_IDENTIFIER_MASK == NETWORK_KEY;
    if security_control & EXTENDED_NONCE == 0
        || security_control & RESERVED_MASK != 0
        || network_key != key_sequence.is_some()
    {
        return Err(SecurityError::InvalidSecurityControl);
    }
    let authenticated_header =
        header_len.saturating_add(ZIGBEE_AUX_LEN + usize::from(key_sequence.is_some()));
    validate_lengths(authenticated_header, payload_len, level)?;
    Ok(level)
}
