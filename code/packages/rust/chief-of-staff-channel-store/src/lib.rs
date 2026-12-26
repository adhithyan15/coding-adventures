//! Crash-safe persistence for encrypted Chief of Staff channels.
//!
//! A [`ChannelStore`] reserves and persists the exact authenticated message
//! header before encryption. This makes the channel sequence durable before it
//! can be used as part of an XChaCha20 nonce. Completed ciphertext records,
//! sealed receiver grants, and receiver cursors are all written idempotently.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Portable D18P state/cursor codecs and stable failure classification.
pub mod profile;

use chief_of_staff_channel_crypto::wire::{
    decode_key_grant, decode_message, decode_message_header, encode_key_grant, encode_message,
    encode_message_header, key_grant_record_key, message_record_key, message_record_prefix,
    receiver_ack_record_key, sequence_state_record_key, ChannelWireError,
    CHANNEL_STORAGE_NAMESPACE, MAX_IDENTITY_BYTES,
};
use chief_of_staff_channel_crypto::{
    decrypt_message, encrypt_message_with_header, plaintext_hash, prepare_message_header_with_hash,
    verify_message_signature, ChannelCryptoError, ChannelId, ChannelMasterKey, EncryptedMessage,
    KeyEpoch, MessageFields, MessageHeader, OriginatorSigningKey, SealedChannelKeyGrant, Sequence,
};
use coding_adventures_json_value::JsonValue;
use storage_core::{
    StorageBackend, StorageError, StorageListOptions, StoragePutInput, StorageRecord,
};

const STATE_MAGIC: &[u8; 4] = b"D18S";
const ACK_MAGIC: &[u8; 4] = b"D18A";
const STORE_WIRE_VERSION: u8 = 1;
const MAX_STATE_HEADER_BYTES: usize = 16 * 1024;
const MAX_CAS_ATTEMPTS: usize = 16;

const STATE_CONTENT_TYPE: &str = "application/vnd.coding-adventures.chief-channel-state-v1";
const MESSAGE_CONTENT_TYPE: &str = "application/vnd.coding-adventures.chief-channel-message-v1";
const GRANT_CONTENT_TYPE: &str = "application/vnd.coding-adventures.chief-channel-key-grant-v1";
const ACK_CONTENT_TYPE: &str = "application/vnd.coding-adventures.chief-channel-ack-v1";

/// Immutable caller-supplied fields for a new channel append.
///
/// The store supplies `channel_id` and the never-resetting durable sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppendRequest {
    /// Canonical 16-byte UUID v7 representation for the message.
    pub message_id: [u8; 16],
    /// Monotonic nanosecond timestamp authenticated with the message.
    pub timestamp_ns: u64,
    /// Entity that authored and signs this message.
    pub originator_id: Vec<u8>,
    /// CMK epoch used for this payload.
    pub key_epoch: KeyEpoch,
    /// MIME content type authenticated with the message.
    pub content_type: String,
}

/// Durable sequence state visible to recovery code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelState {
    /// First sequence that has not yet been reserved.
    pub next_sequence: Sequence,
    /// Exact pre-encryption header awaiting completion, if any.
    pub pending_header: Option<MessageHeader>,
}

/// One ordered page of encrypted channel records.
#[derive(Clone, PartialEq, Eq)]
pub struct MessagePage {
    /// Messages in ascending global channel-sequence order.
    pub messages: Vec<EncryptedMessage>,
    /// Sequence from which the caller should request the next page.
    pub next_start: Option<Sequence>,
}

/// Errors returned by durable channel-store operations.
#[derive(Debug)]
pub enum ChannelStoreError {
    /// The injected storage backend rejected an operation.
    Storage(StorageError),
    /// A persisted channel record failed structural decoding.
    Wire(ChannelWireError),
    /// Channel cryptography rejected an operation.
    Crypto(ChannelCryptoError),
    /// [`ChannelStore::initialize`] has not created durable channel state.
    NotInitialized,
    /// A record was structurally valid but violated a store invariant.
    CorruptRecord(&'static str),
    /// A previous append must be completed or abandoned first.
    PendingAppend(Box<MessageHeader>),
    /// No matching durable reservation exists for this completion attempt.
    NoPendingAppend,
    /// The completion header differs from the durable pending reservation.
    PendingHeaderMismatch,
    /// A create-if-absent record already contains different bytes.
    ConflictingRecord(&'static str),
    /// Repeated compare-and-swap races prevented progress.
    ConcurrentUpdate,
    /// [`ChannelStore::append`] failed after reserving, and could not settle
    /// its own reservation (D18P, "One-call append").
    ///
    /// The channel may still be refusing appends with
    /// [`Self::PendingAppend`]. Once storage recovers, call
    /// [`ChannelStore::abandon_pending_at`] with `sequence`. Whether the
    /// message was stored may be unknown, so read that sequence before
    /// publishing the same payload again.
    ReservationNotReleased {
        /// The sequence this append reserved.
        sequence: Sequence,
        /// Why the commit failed.
        cause: Box<ChannelStoreError>,
        /// Why the reservation could not then be settled.
        release: Box<ChannelStoreError>,
    },
    /// A receiver identifier was empty or exceeded the channel codec bound.
    InvalidReceiverId,
    /// Ordered reads require a nonzero page size.
    InvalidPageSize,
    /// An acknowledgement attempted to move a receiver cursor backwards.
    AcknowledgementRegression {
        /// Current first unread sequence.
        current: Sequence,
        /// Requested first unread sequence.
        attempted: Sequence,
    },
    /// An acknowledgement named a sequence that has not been reserved.
    AcknowledgementAhead {
        /// Durable first unreserved channel sequence.
        next_sequence: Sequence,
        /// Sequence the caller attempted to acknowledge.
        attempted: Sequence,
    },
    /// An acknowledgement would skip a reservation that may still commit.
    AcknowledgementPending {
        /// Sequence whose append has not finished or been abandoned.
        pending: Sequence,
        /// Sequence the caller attempted to acknowledge.
        attempted: Sequence,
    },
}

impl core::fmt::Display for ChannelStoreError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Storage(error) => write!(formatter, "{error}"),
            Self::Wire(error) => write!(formatter, "{error}"),
            Self::Crypto(error) => write!(formatter, "{error}"),
            Self::NotInitialized => formatter.write_str("durable channel state is not initialized"),
            Self::CorruptRecord(message) => write!(formatter, "corrupt channel record: {message}"),
            Self::PendingAppend(_) => formatter.write_str("a channel append is already pending"),
            Self::NoPendingAppend => formatter.write_str("no matching channel append is pending"),
            Self::PendingHeaderMismatch => {
                formatter.write_str("completion header differs from pending channel append")
            }
            Self::ConflictingRecord(kind) => {
                write!(formatter, "conflicting durable {kind} record")
            }
            Self::ConcurrentUpdate => {
                formatter.write_str("channel state changed too many times concurrently")
            }
            Self::ReservationNotReleased {
                sequence,
                cause,
                release,
            } => write!(
                formatter,
                "{cause}; the reservation at sequence {} was not released: {release}",
                sequence.0
            ),
            Self::InvalidReceiverId => formatter.write_str("receiver identifier is invalid"),
            Self::InvalidPageSize => formatter.write_str("message page size must be nonzero"),
            Self::AcknowledgementRegression { current, attempted } => write!(
                formatter,
                "receiver cursor would regress from {} to {}",
                current.0, attempted.0
            ),
            Self::AcknowledgementAhead {
                next_sequence,
                attempted,
            } => write!(
                formatter,
                "cannot acknowledge sequence {} when next unreserved sequence is {}",
                attempted.0, next_sequence.0
            ),
            Self::AcknowledgementPending { pending, attempted } => write!(
                formatter,
                "cannot acknowledge sequence {} while sequence {} is pending",
                attempted.0, pending.0
            ),
        }
    }
}

impl std::error::Error for ChannelStoreError {}

impl From<StorageError> for ChannelStoreError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error)
    }
}

impl From<ChannelWireError> for ChannelStoreError {
    fn from(error: ChannelWireError) -> Self {
        Self::Wire(error)
    }
}

impl From<ChannelCryptoError> for ChannelStoreError {
    fn from(error: ChannelCryptoError) -> Self {
        Self::Crypto(error)
    }
}

/// CAS-backed durable view of one encrypted channel.
pub struct ChannelStore<'a> {
    backend: &'a dyn StorageBackend,
    channel_id: ChannelId,
}

impl<'a> ChannelStore<'a> {
    /// Bind one channel to an injected repository-owned storage backend.
    pub fn new(backend: &'a dyn StorageBackend, channel_id: ChannelId) -> Self {
        Self {
            backend,
            channel_id,
        }
    }

    /// Initialize the backend and atomically create sequence state at zero.
    ///
    /// Reopening an existing channel is idempotent and preserves its state.
    pub fn initialize(&self) -> Result<ChannelState, ChannelStoreError> {
        self.backend.initialize()?;
        if let Some(record) = self.state_record()? {
            return decode_state_record(&record, self.channel_id);
        }

        let initial = ChannelState {
            next_sequence: Sequence(0),
            pending_header: None,
        };
        let input = put_input(
            sequence_state_record_key(self.channel_id),
            STATE_CONTENT_TYPE,
            encode_state(&initial)?,
        )?
        .with_if_absent();
        match self.backend.put(input) {
            Ok(record) => decode_state_record(&record, self.channel_id),
            Err(StorageError::Conflict { .. }) => self.state(),
            Err(error) => Err(error.into()),
        }
    }

    /// Load the current durable sequence and pending-append state.
    pub fn state(&self) -> Result<ChannelState, ChannelStoreError> {
        let record = self
            .state_record()?
            .ok_or(ChannelStoreError::NotInitialized)?;
        decode_state_record(&record, self.channel_id)
    }

    /// Atomically reserve a sequence and persist its exact authenticated header.
    ///
    /// No encryption occurs until this method returns successfully.
    pub fn reserve_append(
        &self,
        request: AppendRequest,
        plaintext: &[u8],
    ) -> Result<MessageHeader, ChannelStoreError> {
        self.reserve_append_with_hash(request, plaintext_hash(plaintext))
    }

    /// [`Self::reserve_append`] from the plaintext's hash alone (D18S P2.6d).
    ///
    /// The store needs the hash only to write it into the header. A caller
    /// that holds no keys, and should not see the plaintext, reserves with
    /// this; the key-holder then encrypts under the returned header and
    /// hands the result to [`Self::commit_encrypted`].
    pub fn reserve_append_with_hash(
        &self,
        request: AppendRequest,
        plaintext_hash: [u8; 32],
    ) -> Result<MessageHeader, ChannelStoreError> {
        self.write_reservation(request, plaintext_hash, &mut None)
    }

    /// The bounded CAS loop of phase 1.
    ///
    /// If the reservation write fails other than by conflict, it may still
    /// have taken effect. `unacknowledged` then receives the header that was
    /// being written, so that [`Self::append`] can look for it.
    fn write_reservation(
        &self,
        request: AppendRequest,
        plaintext_hash: [u8; 32],
        unacknowledged: &mut Option<MessageHeader>,
    ) -> Result<MessageHeader, ChannelStoreError> {
        for _ in 0..MAX_CAS_ATTEMPTS {
            let record = self
                .state_record()?
                .ok_or(ChannelStoreError::NotInitialized)?;
            let state = decode_state_record(&record, self.channel_id)?;
            if let Some(header) = state.pending_header {
                return Err(ChannelStoreError::PendingAppend(Box::new(header)));
            }
            let next = state
                .next_sequence
                .0
                .checked_add(1)
                .map(Sequence)
                .ok_or(ChannelCryptoError::SequenceExhausted)?;
            let header = prepare_message_header_with_hash(
                MessageFields::new(
                    request.message_id,
                    request.timestamp_ns,
                    request.originator_id.clone(),
                    self.channel_id,
                    state.next_sequence,
                    request.key_epoch,
                    request.content_type.clone(),
                ),
                plaintext_hash,
            );
            let updated = ChannelState {
                next_sequence: next,
                pending_header: Some(header.clone()),
            };
            let input = put_input(
                sequence_state_record_key(self.channel_id),
                STATE_CONTENT_TYPE,
                encode_state(&updated)?,
            )?
            .with_if_revision(Some(record.revision));
            match self.backend.put(input) {
                Ok(_) => return Ok(header),
                // A failed condition modified nothing (the storage contract).
                Err(StorageError::Conflict { .. }) => continue,
                Err(error) => {
                    *unacknowledged = Some(header);
                    return Err(error.into());
                }
            }
        }
        Err(ChannelStoreError::ConcurrentUpdate)
    }

    /// Encrypt and idempotently persist one previously reserved append.
    ///
    /// A retry after the message write but before pending-state cleanup returns
    /// the same deterministic ciphertext record and completes cleanup.
    pub fn commit_reserved(
        &self,
        header: &MessageHeader,
        plaintext: &[u8],
        cmk: &ChannelMasterKey,
        signing_key: &OriginatorSigningKey,
    ) -> Result<EncryptedMessage, ChannelStoreError> {
        // Encryption is deterministic (the nonce is the channel and the
        // sequence; Ed25519 signatures are deterministic), so encrypting
        // first and comparing bytes on recovery is the same check as
        // re-encrypting inside the recovery path.
        let message = encrypt_message_with_header(header.clone(), plaintext, cmk, signing_key)?;
        self.commit_encrypted(&message, &signing_key.public_key())
    }

    /// Idempotently persist an already-encrypted message for the pending
    /// reservation its header names (D18S P2.6d).
    ///
    /// This needs no secret key. It checks what can be checked without one:
    /// - the header is the pending one, byte for byte;
    /// - the originator signature verifies under `originator_public_key`;
    /// - a retry after the message write finds exactly these bytes stored.
    ///
    /// `originator_public_key` must come from the channel definition's
    /// originator, never from the message or from whoever submits it.
    /// Otherwise the signature check proves nothing.
    ///
    /// It cannot check that the ciphertext decrypts: only the AEAD tag can,
    /// under the channel key. A correctly signed message with a bad body
    /// stops every receiver at it (D18S P2.6d records this).
    ///
    /// A later [`Self::append`] may finish this commit for its caller, by
    /// clearing the mark, and reserve anew. If the slot at this sequence
    /// holds exactly these bytes, that is still success.
    pub fn commit_encrypted(
        &self,
        message: &EncryptedMessage,
        originator_public_key: &[u8; 32],
    ) -> Result<EncryptedMessage, ChannelStoreError> {
        let header = message.header();
        if header.fields().channel_id() != self.channel_id {
            return Err(ChannelStoreError::PendingHeaderMismatch);
        }
        verify_message_signature(message, originator_public_key)?;
        let encoded = encode_message(message)?;
        let state = self.state()?;
        match state.pending_header {
            Some(ref pending) if pending == header => {}
            Some(_) => {
                // Another reservation is pending. Ours may still have been
                // stored and then finished by a later append.
                let key = message_record_key(self.channel_id, header.fields().sequence());
                if self.record_matches(&key, MESSAGE_CONTENT_TYPE, &encoded)? {
                    return Ok(message.clone());
                }
                return Err(ChannelStoreError::PendingHeaderMismatch);
            }
            None => {
                let key = message_record_key(self.channel_id, header.fields().sequence());
                let Some(record) = self.backend.get(CHANNEL_STORAGE_NAMESPACE, &key)? else {
                    return Err(ChannelStoreError::NoPendingAppend);
                };
                require_content_type(&record, MESSAGE_CONTENT_TYPE)?;
                let stored = decode_message(&record.body)?;
                if stored.header() != header || encoded != record.body {
                    return Err(ChannelStoreError::ConflictingRecord("message"));
                }
                return Ok(stored);
            }
        }

        self.put_idempotent(
            message_record_key(self.channel_id, header.fields().sequence()),
            MESSAGE_CONTENT_TYPE,
            encoded,
            "message",
        )?;
        match self.clear_pending(header) {
            // The message is stored, so a different reservation pending only
            // means that a later append has already cleared ours.
            Ok(()) | Err(ChannelStoreError::PendingHeaderMismatch) => Ok(message.clone()),
            Err(error) => Err(error),
        }
    }

    /// Reserve, encrypt, persist, and finalize one append.
    ///
    /// Two things can leave the channel pending before this append has
    /// stored anything, and both are recovered here (D18P, "Append
    /// protocol"):
    ///
    /// - the reservation write lands but reports failure: the state is read
    ///   once, and if the pending header is the one just written, the append
    ///   carries on;
    /// - an earlier append stored its message but left its pending mark: the
    ///   mark is cleared and this append carries on. The stored message must
    ///   carry the pending header, a valid originator signature, and a body
    ///   that decrypts under `cmk` to the reserved digest. A mark whose slot
    ///   is empty, unreadable or fails any of that, or whose epoch is not
    ///   this request's (the body cannot then be checked), still refuses
    ///   with [`ChannelStoreError::PendingAppend`].
    ///
    /// The caller never sees the reserved header, so only this call can tidy
    /// up after it. A channel allows one pending append; leaving ours behind
    /// after a failed commit would refuse every later append with
    /// [`ChannelStoreError::PendingAppend`]. So a failed commit is settled
    /// before returning (D18P, "One-call append"):
    ///
    /// | message slot for our sequence | what happens            | returns   |
    /// |-------------------------------|-------------------------|-----------|
    /// | empty                         | abandon our reservation | the error |
    /// | holds our message             | clear the pending mark  | `Ok`      |
    /// | holds other bytes, or unread  | nothing                 | both      |
    ///
    /// "Both" is [`ChannelStoreError::ReservationNotReleased`], which is also
    /// returned when the abandon or the clear itself fails. Each is tried
    /// once; [`Self::abandon_pending_at`] recovers later.
    pub fn append(
        &self,
        request: AppendRequest,
        plaintext: &[u8],
        cmk: &ChannelMasterKey,
        signing_key: &OriginatorSigningKey,
    ) -> Result<EncryptedMessage, ChannelStoreError> {
        let public_key = signing_key.public_key();
        let header =
            self.reserve_for_append(request, plaintext_hash(plaintext), cmk, &public_key)?;
        let cause = match self.commit_reserved(&header, plaintext, cmk, signing_key) {
            Ok(message) => return Ok(message),
            Err(cause) => cause,
        };
        match self.settle_failed_commit(&header, plaintext, cmk, signing_key) {
            Ok(Some(stored)) => Ok(stored),
            Ok(None) => Err(cause),
            Err(release) => Err(ChannelStoreError::ReservationNotReleased {
                sequence: header.fields().sequence(),
                cause: Box::new(cause),
                release: Box::new(release),
            }),
        }
    }

    /// Phase 1 of [`Self::append`], finishing at most one earlier append
    /// whose pending mark outlived its stored message.
    fn reserve_for_append(
        &self,
        request: AppendRequest,
        plaintext_hash: [u8; 32],
        cmk: &ChannelMasterKey,
        originator_public_key: &[u8; 32],
    ) -> Result<MessageHeader, ChannelStoreError> {
        let pending = match self.reserve_or_adopt(request.clone(), plaintext_hash) {
            Err(ChannelStoreError::PendingAppend(pending)) => pending,
            outcome => return outcome,
        };
        // `cmk` is the key of this request's epoch, so only a message of that
        // epoch can be checked. Any other keeps its mark.
        if pending.fields().key_epoch() != request.key_epoch
            || !self.slot_holds_message_of(&pending, cmk, originator_public_key)
        {
            return Err(ChannelStoreError::PendingAppend(pending));
        }
        match self.clear_pending(&pending) {
            // A different header pending means a concurrent writer already
            // cleared this one. The reservation below reports theirs.
            Ok(()) | Err(ChannelStoreError::PendingHeaderMismatch) => {
                self.reserve_or_adopt(request, plaintext_hash)
            }
            Err(error) => Err(error),
        }
    }

    /// Reserve, adopting a reservation that landed although its write
    /// reported failure.
    fn reserve_or_adopt(
        &self,
        request: AppendRequest,
        plaintext_hash: [u8; 32],
    ) -> Result<MessageHeader, ChannelStoreError> {
        let mut unacknowledged = None;
        let cause = match self.write_reservation(request, plaintext_hash, &mut unacknowledged) {
            Ok(header) => return Ok(header),
            Err(cause) => cause,
        };
        let Some(header) = unacknowledged else {
            return Err(cause);
        };
        // One look. If it fails too, the original error stands.
        match self.state() {
            Ok(state) if state.pending_header.as_ref() == Some(&header) => Ok(header),
            _ => Err(cause),
        }
    }

    /// Whether the slot at `pending`'s sequence holds the message that
    /// reservation was for.
    ///
    /// The whole stored header must equal the pending one, so the message id,
    /// sequence and plaintext digest all match. The signature covers only
    /// that header, which anyone could copy, so the body must also decrypt
    /// under `cmk`: that checks the tag and that the plaintext has the
    /// reserved digest. The plaintext is dropped at once. An empty,
    /// unreadable or undecodable slot is a "no": the mark then stays.
    fn slot_holds_message_of(
        &self,
        pending: &MessageHeader,
        cmk: &ChannelMasterKey,
        originator_public_key: &[u8; 32],
    ) -> bool {
        let key = message_record_key(self.channel_id, pending.fields().sequence());
        let Ok(Some(record)) = self.backend.get(CHANNEL_STORAGE_NAMESPACE, &key) else {
            return false;
        };
        record.content_type == MESSAGE_CONTENT_TYPE
            && decode_message(&record.body).is_ok_and(|stored| {
                stored.header() == pending
                    && verify_message_signature(&stored, originator_public_key).is_ok()
                    && decrypt_message(&stored, cmk, originator_public_key).is_ok()
            })
    }

    /// After a failed commit, settle the reservation named by `header`.
    ///
    /// The commit writes the message first and clears the pending mark
    /// second, and either write may report failure after taking effect. So
    /// the error alone does not say how far it got: the message slot does.
    ///
    /// Returns the message if it turned out to be stored, which makes the
    /// append a success. Receivers can already read it, so reporting failure
    /// would only invite the caller to publish the payload twice. Returns
    /// `None` when nothing of this append is stored or still pending.
    fn settle_failed_commit(
        &self,
        header: &MessageHeader,
        plaintext: &[u8],
        cmk: &ChannelMasterKey,
        signing_key: &OriginatorSigningKey,
    ) -> Result<Option<EncryptedMessage>, ChannelStoreError> {
        let key = message_record_key(self.channel_id, header.fields().sequence());
        // If this read fails we cannot tell, so we abandon nothing.
        let Some(record) = self.backend.get(CHANNEL_STORAGE_NAMESPACE, &key)? else {
            // Nothing stored. Match the whole header, so that a reservation
            // another writer holds by now is left alone.
            self.abandon_pending_if(|pending| pending == header)?;
            return Ok(None);
        };
        // Encryption is deterministic, so our message can be rebuilt and
        // compared byte for byte.
        let message = encrypt_message_with_header(header.clone(), plaintext, cmk, signing_key)?;
        if record.content_type != MESSAGE_CONTENT_TYPE || record.body != encode_message(&message)? {
            return Err(ChannelStoreError::ConflictingRecord("message"));
        }
        match self.clear_pending(header) {
            // A different reservation pending means ours is already cleared.
            Ok(()) | Err(ChannelStoreError::PendingHeaderMismatch) => Ok(Some(message)),
            Err(error) => Err(error),
        }
    }

    /// Clear a pending append while permanently consuming its sequence.
    ///
    /// Returns the abandoned header, or `None` when no append was pending.
    pub fn abandon_pending(&self) -> Result<Option<MessageHeader>, ChannelStoreError> {
        self.abandon_pending_if(|_| true)
    }

    /// Abandon the pending append only if it is at `sequence` (D18S P2.6d).
    ///
    /// A broker abandons the reservation it made, and no other: if another
    /// append is pending by the time this runs, it is left alone. Returns
    /// whether a reservation was abandoned.
    pub fn abandon_pending_at(&self, sequence: Sequence) -> Result<bool, ChannelStoreError> {
        Ok(self
            .abandon_pending_if(|header| header.fields().sequence() == sequence)?
            .is_some())
    }

    fn abandon_pending_if(
        &self,
        matches: impl Fn(&MessageHeader) -> bool,
    ) -> Result<Option<MessageHeader>, ChannelStoreError> {
        for _ in 0..MAX_CAS_ATTEMPTS {
            let record = self
                .state_record()?
                .ok_or(ChannelStoreError::NotInitialized)?;
            let state = decode_state_record(&record, self.channel_id)?;
            let Some(header) = state.pending_header else {
                return Ok(None);
            };
            if !matches(&header) {
                return Ok(None);
            }
            let updated = ChannelState {
                next_sequence: state.next_sequence,
                pending_header: None,
            };
            let input = put_input(
                sequence_state_record_key(self.channel_id),
                STATE_CONTENT_TYPE,
                encode_state(&updated)?,
            )?
            .with_if_revision(Some(record.revision));
            match self.backend.put(input) {
                Ok(_) => return Ok(Some(header)),
                Err(StorageError::Conflict { .. }) => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Err(ChannelStoreError::ConcurrentUpdate)
    }

    /// Read encrypted messages in ascending sequence order.
    ///
    /// Abandoned sequence gaps are omitted. `next_start` is populated only
    /// when the backend reports another ordered page.
    pub fn read_messages(
        &self,
        start: Sequence,
        page_size: usize,
    ) -> Result<MessagePage, ChannelStoreError> {
        if page_size == 0 {
            return Err(ChannelStoreError::InvalidPageSize);
        }
        let prefix = message_record_prefix(self.channel_id);
        let cursor = start
            .0
            .checked_sub(1)
            .map(|previous| message_record_key(self.channel_id, Sequence(previous)));
        let page = self.backend.list(
            CHANNEL_STORAGE_NAMESPACE,
            StorageListOptions {
                prefix: Some(prefix),
                recursive: true,
                page_size: Some(page_size),
                cursor,
            },
        )?;
        let has_more = page.next_cursor.is_some();
        let mut messages = Vec::with_capacity(page.records.len());
        for record in page.records {
            require_content_type(&record, MESSAGE_CONTENT_TYPE)?;
            let message = decode_message(&record.body)?;
            if message.header().fields().channel_id() != self.channel_id
                || message.header().fields().sequence() < start
                || record.key
                    != message_record_key(self.channel_id, message.header().fields().sequence())
            {
                return Err(ChannelStoreError::CorruptRecord(
                    "message body does not match storage key",
                ));
            }
            if messages.last().is_some_and(|previous: &EncryptedMessage| {
                previous.header().fields().sequence() >= message.header().fields().sequence()
            }) {
                return Err(ChannelStoreError::CorruptRecord(
                    "message records are not strictly ordered",
                ));
            }
            messages.push(message);
        }
        let next_start = if has_more {
            let last = messages.last().ok_or(ChannelStoreError::CorruptRecord(
                "backend returned an empty page with a continuation",
            ))?;
            Some(Sequence(
                last.header().fields().sequence().0.checked_add(1).ok_or(
                    ChannelStoreError::CorruptRecord("message continuation exceeds sequence range"),
                )?,
            ))
        } else {
            None
        };
        Ok(MessagePage {
            messages,
            next_start,
        })
    }

    /// Read one ordered page beginning at a receiver's first unread sequence.
    pub fn read_for_receiver(
        &self,
        receiver_id: &[u8],
        page_size: usize,
    ) -> Result<MessagePage, ChannelStoreError> {
        let cursor = self.receiver_cursor(receiver_id)?;
        self.read_messages(cursor, page_size)
    }

    /// Return the receiver's first unread sequence, defaulting to zero.
    pub fn receiver_cursor(&self, receiver_id: &[u8]) -> Result<Sequence, ChannelStoreError> {
        validate_receiver_id(receiver_id)?;
        let key = receiver_ack_record_key(self.channel_id, receiver_id);
        let Some(record) = self.backend.get(CHANNEL_STORAGE_NAMESPACE, &key)? else {
            return Ok(Sequence(0));
        };
        require_content_type(&record, ACK_CONTENT_TYPE)?;
        decode_cursor(&record.body)
    }

    /// Monotonically acknowledge every sequence through `acknowledged`.
    ///
    /// The persisted cursor is the following sequence, which becomes the first
    /// unread sequence on the receiver's next read.
    pub fn acknowledge(
        &self,
        receiver_id: &[u8],
        acknowledged: Sequence,
    ) -> Result<Sequence, ChannelStoreError> {
        validate_receiver_id(receiver_id)?;
        let state = self.state()?;
        if acknowledged >= state.next_sequence {
            return Err(ChannelStoreError::AcknowledgementAhead {
                next_sequence: state.next_sequence,
                attempted: acknowledged,
            });
        }
        if let Some(pending) = state.pending_header {
            if acknowledged >= pending.fields().sequence() {
                return Err(ChannelStoreError::AcknowledgementPending {
                    pending: pending.fields().sequence(),
                    attempted: acknowledged,
                });
            }
        }
        let desired = acknowledged
            .0
            .checked_add(1)
            .map(Sequence)
            .ok_or(ChannelCryptoError::SequenceExhausted)?;
        let key = receiver_ack_record_key(self.channel_id, receiver_id);
        for _ in 0..MAX_CAS_ATTEMPTS {
            match self.backend.get(CHANNEL_STORAGE_NAMESPACE, &key)? {
                None => {
                    let input = put_input(key.clone(), ACK_CONTENT_TYPE, encode_cursor(desired))?
                        .with_if_absent();
                    match self.backend.put(input) {
                        Ok(_) => return Ok(desired),
                        Err(StorageError::Conflict { .. }) => continue,
                        Err(error) => return Err(error.into()),
                    }
                }
                Some(record) => {
                    require_content_type(&record, ACK_CONTENT_TYPE)?;
                    let current = decode_cursor(&record.body)?;
                    if desired < current {
                        return Err(ChannelStoreError::AcknowledgementRegression {
                            current,
                            attempted: desired,
                        });
                    }
                    if desired == current {
                        return Ok(current);
                    }
                    let input = put_input(key.clone(), ACK_CONTENT_TYPE, encode_cursor(desired))?
                        .with_if_revision(Some(record.revision));
                    match self.backend.put(input) {
                        Ok(_) => return Ok(desired),
                        Err(StorageError::Conflict { .. }) => continue,
                        Err(error) => return Err(error.into()),
                    }
                }
            }
        }
        Err(ChannelStoreError::ConcurrentUpdate)
    }

    /// Idempotently persist a receiver-bound sealed key grant.
    pub fn save_key_grant(&self, grant: &SealedChannelKeyGrant) -> Result<(), ChannelStoreError> {
        if grant.channel_id != self.channel_id {
            return Err(ChannelStoreError::CorruptRecord(
                "key grant belongs to another channel",
            ));
        }
        validate_receiver_id(&grant.receiver_id)?;
        self.put_idempotent(
            key_grant_record_key(self.channel_id, grant.key_epoch, &grant.receiver_id),
            GRANT_CONTENT_TYPE,
            encode_key_grant(grant)?,
            "key grant",
        )
    }

    /// Load a sealed key grant for one receiver and epoch.
    pub fn key_grant(
        &self,
        key_epoch: KeyEpoch,
        receiver_id: &[u8],
    ) -> Result<Option<SealedChannelKeyGrant>, ChannelStoreError> {
        validate_receiver_id(receiver_id)?;
        let key = key_grant_record_key(self.channel_id, key_epoch, receiver_id);
        let Some(record) = self.backend.get(CHANNEL_STORAGE_NAMESPACE, &key)? else {
            return Ok(None);
        };
        require_content_type(&record, GRANT_CONTENT_TYPE)?;
        let grant = decode_key_grant(&record.body)?;
        if grant.channel_id != self.channel_id
            || grant.key_epoch != key_epoch
            || grant.receiver_id != receiver_id
        {
            return Err(ChannelStoreError::CorruptRecord(
                "key grant body does not match storage key",
            ));
        }
        Ok(Some(grant))
    }

    fn state_record(&self) -> Result<Option<StorageRecord>, ChannelStoreError> {
        Ok(self.backend.get(
            CHANNEL_STORAGE_NAMESPACE,
            &sequence_state_record_key(self.channel_id),
        )?)
    }

    fn put_idempotent(
        &self,
        key: String,
        content_type: &'static str,
        body: Vec<u8>,
        kind: &'static str,
    ) -> Result<(), ChannelStoreError> {
        let input = put_input(key.clone(), content_type, body.clone())?.with_if_absent();
        match self.backend.put(input) {
            Ok(_) => Ok(()),
            Err(StorageError::Conflict { .. }) => {
                if self.record_matches(&key, content_type, &body)? {
                    Ok(())
                } else {
                    Err(ChannelStoreError::ConflictingRecord(kind))
                }
            }
            Err(error) => Err(error.into()),
        }
    }

    fn record_matches(
        &self,
        key: &str,
        content_type: &str,
        body: &[u8],
    ) -> Result<bool, ChannelStoreError> {
        Ok(self
            .backend
            .get(CHANNEL_STORAGE_NAMESPACE, key)?
            .is_some_and(|record| record.content_type == content_type && record.body == body))
    }

    fn clear_pending(&self, expected: &MessageHeader) -> Result<(), ChannelStoreError> {
        for _ in 0..MAX_CAS_ATTEMPTS {
            let record = self
                .state_record()?
                .ok_or(ChannelStoreError::NotInitialized)?;
            let state = decode_state_record(&record, self.channel_id)?;
            match state.pending_header {
                None => return Ok(()),
                Some(ref pending) if pending == expected => {}
                Some(_) => return Err(ChannelStoreError::PendingHeaderMismatch),
            }
            let updated = ChannelState {
                next_sequence: state.next_sequence,
                pending_header: None,
            };
            let input = put_input(
                sequence_state_record_key(self.channel_id),
                STATE_CONTENT_TYPE,
                encode_state(&updated)?,
            )?
            .with_if_revision(Some(record.revision));
            match self.backend.put(input) {
                Ok(_) => return Ok(()),
                Err(StorageError::Conflict { .. }) => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Err(ChannelStoreError::ConcurrentUpdate)
    }
}

fn put_input(
    key: String,
    content_type: &'static str,
    body: Vec<u8>,
) -> Result<StoragePutInput, StorageError> {
    StoragePutInput::new(
        CHANNEL_STORAGE_NAMESPACE,
        key,
        content_type,
        JsonValue::Object(vec![]),
        body,
    )
}

fn validate_receiver_id(receiver_id: &[u8]) -> Result<(), ChannelStoreError> {
    if receiver_id.is_empty() || receiver_id.len() > MAX_IDENTITY_BYTES {
        return Err(ChannelStoreError::InvalidReceiverId);
    }
    Ok(())
}

fn require_content_type(record: &StorageRecord, expected: &str) -> Result<(), ChannelStoreError> {
    if record.content_type != expected {
        return Err(ChannelStoreError::CorruptRecord(
            "record content type does not match its key",
        ));
    }
    Ok(())
}

fn encode_state(state: &ChannelState) -> Result<Vec<u8>, ChannelStoreError> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(STATE_MAGIC);
    bytes.push(STORE_WIRE_VERSION);
    bytes.extend_from_slice(&state.next_sequence.0.to_be_bytes());
    match &state.pending_header {
        None => bytes.push(0),
        Some(header) => {
            let encoded_header = encode_message_header(header)?;
            if encoded_header.len() > MAX_STATE_HEADER_BYTES {
                return Err(ChannelStoreError::CorruptRecord(
                    "pending message header exceeds store bound",
                ));
            }
            bytes.push(1);
            bytes.extend_from_slice(&(encoded_header.len() as u32).to_be_bytes());
            bytes.extend_from_slice(&encoded_header);
        }
    }
    Ok(bytes)
}

fn decode_state_record(
    record: &StorageRecord,
    channel_id: ChannelId,
) -> Result<ChannelState, ChannelStoreError> {
    require_content_type(record, STATE_CONTENT_TYPE)?;
    decode_state(&record.body, channel_id)
}

fn decode_state(bytes: &[u8], channel_id: ChannelId) -> Result<ChannelState, ChannelStoreError> {
    if bytes.len() < 14 || &bytes[..4] != STATE_MAGIC {
        return Err(ChannelStoreError::CorruptRecord("invalid state envelope"));
    }
    if bytes[4] != STORE_WIRE_VERSION {
        return Err(ChannelStoreError::CorruptRecord(
            "unsupported state version",
        ));
    }
    let next_sequence =
        Sequence(u64::from_be_bytes(bytes[5..13].try_into().map_err(
            |_| ChannelStoreError::CorruptRecord("truncated state sequence"),
        )?));
    let pending_header = match bytes[13] {
        0 if bytes.len() == 14 => None,
        1 if bytes.len() >= 18 => {
            let length = u32::from_be_bytes(
                bytes[14..18]
                    .try_into()
                    .map_err(|_| ChannelStoreError::CorruptRecord("truncated header length"))?,
            ) as usize;
            if length > MAX_STATE_HEADER_BYTES || bytes.len() != 18 + length {
                return Err(ChannelStoreError::CorruptRecord(
                    "invalid pending header length",
                ));
            }
            Some(decode_message_header(&bytes[18..])?)
        }
        _ => {
            return Err(ChannelStoreError::CorruptRecord(
                "invalid pending state flag",
            ))
        }
    };
    if let Some(header) = &pending_header {
        if header.fields().channel_id() != channel_id
            || header.fields().sequence().0.checked_add(1).map(Sequence) != Some(next_sequence)
        {
            return Err(ChannelStoreError::CorruptRecord(
                "pending header violates channel sequence state",
            ));
        }
    }
    Ok(ChannelState {
        next_sequence,
        pending_header,
    })
}

fn encode_cursor(cursor: Sequence) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(13);
    bytes.extend_from_slice(ACK_MAGIC);
    bytes.push(STORE_WIRE_VERSION);
    bytes.extend_from_slice(&cursor.0.to_be_bytes());
    bytes
}

fn decode_cursor(bytes: &[u8]) -> Result<Sequence, ChannelStoreError> {
    if bytes.len() != 13 || &bytes[..4] != ACK_MAGIC {
        return Err(ChannelStoreError::CorruptRecord(
            "invalid receiver cursor envelope",
        ));
    }
    if bytes[4] != STORE_WIRE_VERSION {
        return Err(ChannelStoreError::CorruptRecord(
            "unsupported receiver cursor version",
        ));
    }
    Ok(Sequence(u64::from_be_bytes(
        bytes[5..13]
            .try_into()
            .map_err(|_| ChannelStoreError::CorruptRecord("truncated receiver cursor"))?,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chief_of_staff_channel_crypto::{seal_channel_key, ReceiverKeyPair};
    use std::path::PathBuf;
    use std::sync::Mutex;
    use storage_core::{InMemoryStorageBackend, Revision, StorageLease, StoragePage, StorageStat};
    use storage_local_folder::LocalFolderStorageBackend;

    fn channel_id() -> ChannelId {
        ChannelId([0x51; 16])
    }

    fn request(message_id_byte: u8) -> AppendRequest {
        AppendRequest {
            message_id: [message_id_byte; 16],
            timestamp_ns: 1_725_000_000_000_000_000 + u64::from(message_id_byte),
            originator_id: b"originator".to_vec(),
            key_epoch: KeyEpoch(3),
            content_type: "text/plain".to_owned(),
        }
    }

    fn keys() -> (ChannelMasterKey, OriginatorSigningKey) {
        (
            ChannelMasterKey::from_bytes([0xa5; 32]),
            OriginatorSigningKey::from_seed([0x37; 32]),
        )
    }

    fn temp_root(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "chief-channel-store-{label}-{}-{}",
            std::process::id(),
            storage_core::now_utc_ms()
        ))
    }

    #[test]
    fn reserves_before_encrypting_and_clears_after_commit() {
        let backend = InMemoryStorageBackend::new();
        let store = ChannelStore::new(&backend, channel_id());
        assert_eq!(store.initialize().unwrap().next_sequence, Sequence(0));
        let header = store.reserve_append(request(1), b"hello").unwrap();
        assert_eq!(header.fields().sequence(), Sequence(0));
        assert_eq!(store.state().unwrap().pending_header, Some(header.clone()));
        assert!(backend
            .get(
                CHANNEL_STORAGE_NAMESPACE,
                &message_record_key(channel_id(), Sequence(0))
            )
            .unwrap()
            .is_none());

        let (cmk, signing_key) = keys();
        let message = store
            .commit_reserved(&header, b"hello", &cmk, &signing_key)
            .unwrap();
        assert_eq!(store.state().unwrap().pending_header, None);
        assert_eq!(
            decrypt_message(&message, &cmk, &signing_key.public_key()).unwrap(),
            b"hello"
        );
    }

    #[test]
    fn restart_recovers_exact_header_and_commit_retry_is_idempotent() {
        let backend = InMemoryStorageBackend::new();
        let header = {
            let first = ChannelStore::new(&backend, channel_id());
            first.initialize().unwrap();
            first.reserve_append(request(2), b"recover me").unwrap()
        };

        let recovered = ChannelStore::new(&backend, channel_id());
        assert_eq!(
            recovered.initialize().unwrap().pending_header,
            Some(header.clone())
        );
        let (cmk, signing_key) = keys();
        assert!(matches!(
            recovered.commit_reserved(&header, b"wrong", &cmk, &signing_key),
            Err(ChannelStoreError::Crypto(
                ChannelCryptoError::PlaintextHashMismatch
            ))
        ));
        let first_commit = recovered
            .commit_reserved(&header, b"recover me", &cmk, &signing_key)
            .unwrap();
        let retry = recovered
            .commit_reserved(&header, b"recover me", &cmk, &signing_key)
            .unwrap();
        assert!(first_commit == retry);
    }

    /// Every record under the channel, as stored bytes.
    fn records(backend: &InMemoryStorageBackend) -> Vec<(String, Vec<u8>)> {
        let mut out: Vec<_> = backend
            .list(
                CHANNEL_STORAGE_NAMESPACE,
                StorageListOptions {
                    recursive: true,
                    ..StorageListOptions::default()
                },
            )
            .unwrap()
            .records
            .into_iter()
            .map(|record| (record.key, record.body))
            .collect();
        out.sort();
        out
    }

    #[test]
    fn abandoning_at_a_sequence_leaves_any_other_reservation_alone() {
        let backend = InMemoryStorageBackend::new();
        let store = ChannelStore::new(&backend, channel_id());
        store.initialize().unwrap();
        assert!(
            !store.abandon_pending_at(Sequence(0)).unwrap(),
            "nothing pending"
        );
        let header = store.reserve_append(request(1), b"pending").unwrap();
        assert!(!store.abandon_pending_at(Sequence(7)).unwrap());
        assert_eq!(store.state().unwrap().pending_header, Some(header));
        assert!(store.abandon_pending_at(Sequence(0)).unwrap());
        let state = store.state().unwrap();
        assert_eq!(state.pending_header, None);
        // The abandoned sequence stays consumed.
        assert_eq!(state.next_sequence, Sequence(1));
    }

    #[test]
    fn the_key_free_split_stores_exactly_what_append_stores() {
        // D18S P2.6d: the daemon reserves from a hash and commits bytes the
        // broker encrypted. The records must be identical to a one-process
        // append, so nothing downstream can tell the two apart.
        let (cmk, signing_key) = keys();
        let together = InMemoryStorageBackend::new();
        let store = ChannelStore::new(&together, channel_id());
        store.initialize().unwrap();
        store
            .append(request(1), b"first", &cmk, &signing_key)
            .unwrap();
        store
            .append(request(2), b"second", &cmk, &signing_key)
            .unwrap();

        let split = InMemoryStorageBackend::new();
        let daemon = ChannelStore::new(&split, channel_id());
        daemon.initialize().unwrap();
        for (id, plaintext) in [(1u8, &b"first"[..]), (2, &b"second"[..])] {
            // Daemon side: only the hash.
            let header = daemon
                .reserve_append_with_hash(request(id), plaintext_hash(plaintext))
                .unwrap();
            // Broker side: the keys.
            let message =
                encrypt_message_with_header(header, plaintext, &cmk, &signing_key).unwrap();
            // Daemon side again: opaque bytes.
            daemon
                .commit_encrypted(&message, &signing_key.public_key())
                .unwrap();
        }
        // The state record and two messages, at least.
        assert!(records(&together).len() >= 3);
        assert_eq!(records(&together), records(&split));
    }

    #[test]
    fn a_key_free_commit_must_carry_the_pending_header() {
        let (cmk, signing_key) = keys();
        let backend = InMemoryStorageBackend::new();
        let store = ChannelStore::new(&backend, channel_id());
        store.initialize().unwrap();
        let pending = store
            .reserve_append_with_hash(request(1), plaintext_hash(b"reserved"))
            .unwrap();

        // Another plaintext under another hash: not the pending header.
        let other = prepare_message_header_with_hash(
            MessageFields::new(
                [1; 16],
                pending.fields().timestamp_ns(),
                b"originator".to_vec(),
                channel_id(),
                pending.fields().sequence(),
                KeyEpoch(3),
                "text/plain".to_owned(),
            ),
            plaintext_hash(b"swapped"),
        );
        let swapped = encrypt_message_with_header(other, b"swapped", &cmk, &signing_key).unwrap();
        assert!(matches!(
            store.commit_encrypted(&swapped, &signing_key.public_key()),
            Err(ChannelStoreError::PendingHeaderMismatch)
        ));

        // The right header for a different channel is refused too.
        let elsewhere = ChannelStore::new(&backend, ChannelId([0x52; 16]));
        elsewhere.initialize().unwrap();
        let message =
            encrypt_message_with_header(pending.clone(), b"reserved", &cmk, &signing_key).unwrap();
        assert!(matches!(
            elsewhere.commit_encrypted(&message, &signing_key.public_key()),
            Err(ChannelStoreError::PendingHeaderMismatch)
        ));
        // Nothing was written, and the reservation still stands.
        assert_eq!(store.state().unwrap().pending_header, Some(pending));
    }

    #[test]
    fn a_key_free_commit_retry_is_idempotent_and_other_bytes_conflict() {
        let (cmk, signing_key) = keys();
        let backend = InMemoryStorageBackend::new();
        let store = ChannelStore::new(&backend, channel_id());
        store.initialize().unwrap();
        let header = store
            .reserve_append_with_hash(request(4), plaintext_hash(b"once"))
            .unwrap();
        let message =
            encrypt_message_with_header(header.clone(), b"once", &cmk, &signing_key).unwrap();
        let public_key = signing_key.public_key();
        // Signed by anyone else: refused before anything is written.
        let impostor = OriginatorSigningKey::from_seed([0x38; 32]);
        let unsigned =
            encrypt_message_with_header(header.clone(), b"once", &cmk, &impostor).unwrap();
        assert!(matches!(
            store.commit_encrypted(&unsigned, &public_key),
            Err(ChannelStoreError::Crypto(
                ChannelCryptoError::InvalidMessageSignature
            ))
        ));
        assert_eq!(store.state().unwrap().pending_header, Some(header.clone()));

        let first = store.commit_encrypted(&message, &public_key).unwrap();
        assert!(store.commit_encrypted(&message, &public_key).unwrap() == first);

        // The same header under another key: same sequence, other bytes.
        let other_key = ChannelMasterKey::from_bytes([0x5b; 32]);
        let forged =
            encrypt_message_with_header(header, b"once", &other_key, &signing_key).unwrap();
        assert!(matches!(
            store.commit_encrypted(&forged, &public_key),
            Err(ChannelStoreError::ConflictingRecord("message"))
        ));
    }

    #[test]
    fn retry_after_ciphertext_write_finishes_pending_cleanup() {
        let backend = InMemoryStorageBackend::new();
        let store = ChannelStore::new(&backend, channel_id());
        store.initialize().unwrap();
        let header = store.reserve_append(request(9), b"written once").unwrap();
        let (cmk, signing_key) = keys();
        let written =
            encrypt_message_with_header(header.clone(), b"written once", &cmk, &signing_key)
                .unwrap();
        backend
            .put(
                put_input(
                    message_record_key(channel_id(), header.fields().sequence()),
                    MESSAGE_CONTENT_TYPE,
                    encode_message(&written).unwrap(),
                )
                .unwrap()
                .with_if_absent(),
            )
            .unwrap();

        let recovered = ChannelStore::new(&backend, channel_id());
        let committed = recovered
            .commit_reserved(&header, b"written once", &cmk, &signing_key)
            .unwrap();
        assert!(committed == written);
        assert_eq!(recovered.state().unwrap().pending_header, None);
    }

    #[test]
    fn local_folder_restart_recovers_and_commits_reservation() {
        let root = temp_root("restart");
        let header = {
            let backend = LocalFolderStorageBackend::new(&root);
            let store = ChannelStore::new(&backend, channel_id());
            store.initialize().unwrap();
            store.reserve_append(request(10), b"disk recovery").unwrap()
        };

        {
            let backend = LocalFolderStorageBackend::new(&root);
            let store = ChannelStore::new(&backend, channel_id());
            assert_eq!(
                store.initialize().unwrap().pending_header,
                Some(header.clone())
            );
            let (cmk, signing_key) = keys();
            store
                .commit_reserved(&header, b"disk recovery", &cmk, &signing_key)
                .unwrap();
            assert_eq!(
                store.read_messages(Sequence(0), 10).unwrap().messages.len(),
                1
            );
        }

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn abandoned_sequences_stay_consumed_and_reads_skip_gaps() {
        let backend = InMemoryStorageBackend::new();
        let store = ChannelStore::new(&backend, channel_id());
        store.initialize().unwrap();
        let abandoned = store.reserve_append(request(3), b"abandon").unwrap();
        assert_eq!(store.abandon_pending().unwrap(), Some(abandoned));

        let (cmk, signing_key) = keys();
        let committed = store
            .append(request(4), b"kept", &cmk, &signing_key)
            .unwrap();
        assert_eq!(committed.header().fields().sequence(), Sequence(1));
        let page = store.read_messages(Sequence(0), 10).unwrap();
        assert!(page.messages == vec![committed]);
        assert_eq!(page.next_start, None);
    }

    #[test]
    fn ordered_pages_and_receiver_cursors_are_monotonic() {
        let backend = InMemoryStorageBackend::new();
        let store = ChannelStore::new(&backend, channel_id());
        store.initialize().unwrap();
        let (cmk, signing_key) = keys();
        for byte in 0..3 {
            store
                .append(request(byte), &[byte], &cmk, &signing_key)
                .unwrap();
        }
        let first = store.read_for_receiver(b"receiver", 2).unwrap();
        assert_eq!(
            first
                .messages
                .iter()
                .map(|message| message.header().fields().sequence())
                .collect::<Vec<_>>(),
            vec![Sequence(0), Sequence(1)]
        );
        assert_eq!(first.next_start, Some(Sequence(2)));
        assert_eq!(
            store.acknowledge(b"receiver", Sequence(1)).unwrap(),
            Sequence(2)
        );
        assert_eq!(store.receiver_cursor(b"receiver").unwrap(), Sequence(2));
        assert_eq!(
            store.read_for_receiver(b"receiver", 2).unwrap().messages[0]
                .header()
                .fields()
                .sequence(),
            Sequence(2)
        );
        assert!(matches!(
            store.acknowledge(b"receiver", Sequence(0)),
            Err(ChannelStoreError::AcknowledgementRegression { .. })
        ));
        assert!(matches!(
            store.acknowledge(b"receiver", Sequence(3)),
            Err(ChannelStoreError::AcknowledgementAhead { .. })
        ));
    }

    #[test]
    fn receiver_cannot_acknowledge_a_pending_append() {
        let backend = InMemoryStorageBackend::new();
        let store = ChannelStore::new(&backend, channel_id());
        store.initialize().unwrap();
        store.reserve_append(request(11), b"not committed").unwrap();
        assert!(matches!(
            store.acknowledge(b"receiver", Sequence(0)),
            Err(ChannelStoreError::AcknowledgementPending {
                pending: Sequence(0),
                attempted: Sequence(0)
            })
        ));
    }

    #[test]
    fn sealed_grants_round_trip_idempotently() {
        let backend = InMemoryStorageBackend::new();
        let store = ChannelStore::new(&backend, channel_id());
        store.initialize().unwrap();
        let (cmk, signing_key) = keys();
        let receiver = ReceiverKeyPair::from_private_key([0x92; 32]).unwrap();
        let grant = seal_channel_key(
            b"originator",
            b"receiver",
            channel_id(),
            KeyEpoch(3),
            &cmk,
            &receiver.public_key(),
            &signing_key,
        )
        .unwrap();
        store.save_key_grant(&grant).unwrap();
        store.save_key_grant(&grant).unwrap();
        assert!(store.key_grant(KeyEpoch(3), b"receiver").unwrap() == Some(grant));
    }

    #[test]
    fn corrupt_state_fails_closed() {
        let backend = InMemoryStorageBackend::new();
        backend.initialize().unwrap();
        backend
            .put(
                put_input(
                    sequence_state_record_key(channel_id()),
                    STATE_CONTENT_TYPE,
                    b"not state".to_vec(),
                )
                .unwrap(),
            )
            .unwrap();
        let store = ChannelStore::new(&backend, channel_id());
        assert!(matches!(
            store.initialize(),
            Err(ChannelStoreError::CorruptRecord(_))
        ));
    }

    // -----------------------------------------------------------------
    // A failed commit inside `append` (#22542).
    //
    // `append` owns its reservation: the caller never sees the header. The
    // backend below is the real in-memory one, except that chosen calls
    // fail. Each fault names a call by its operation and key, lets `skip`
    // matching calls through, and then fires once.
    // -----------------------------------------------------------------

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Call {
        Get,
        Put,
    }

    #[derive(Clone, Copy)]
    enum Effect {
        /// Fail without touching storage.
        Refuse,
        /// Perform the write, then report failure: a lost acknowledgement.
        LandThenRefuse,
        /// Another writer takes over the channel first: ours is abandoned
        /// and theirs is reserved. Then this call fails.
        Supersede,
        /// Another writer takes over just before this write, which then
        /// reaches the real backend with a revision that is now stale.
        Overtake,
        /// Another writer rewrites the same state bytes just before this
        /// write: only the revision changes.
        Touch,
        /// Perform the write, then report a conflict. A conforming backend
        /// never does this; it shows that a conflict is not read as a lost
        /// acknowledgement.
        LandThenConflict,
    }

    struct Fault {
        call: Call,
        key: &'static str,
        skip: usize,
        effect: Effect,
    }

    const STATE_KEY: &str = "/state/next-sequence";
    const MESSAGE_KEY: &str = "/messages/";

    fn fault(call: Call, key: &'static str, skip: usize, effect: Effect) -> Fault {
        Fault {
            call,
            key,
            skip,
            effect,
        }
    }

    #[derive(Default)]
    struct FaultyBackend {
        inner: InMemoryStorageBackend,
        faults: Mutex<Vec<Fault>>,
    }

    impl FaultyBackend {
        fn arm(&self, faults: impl IntoIterator<Item = Fault>) {
            self.faults.lock().unwrap().extend(faults);
        }

        /// The effect due on this call, if any.
        fn due(&self, call: Call, key: &str) -> Option<Effect> {
            let mut faults = self.faults.lock().unwrap();
            let index = faults
                .iter()
                .position(|fault| fault.call == call && key.contains(fault.key))?;
            if faults[index].skip > 0 {
                faults[index].skip -= 1;
                return None;
            }
            Some(faults.remove(index).effect)
        }

        /// The message names the failed operation, so a test can tell which
        /// failure it was given.
        fn injected(call: Call) -> StorageError {
            StorageError::Backend {
                message: match call {
                    Call::Get => "injected get fault".to_owned(),
                    Call::Put => "injected put fault".to_owned(),
                },
            }
        }

        fn take_over(&self) {
            let rival = ChannelStore::new(&self.inner, channel_id());
            rival.abandon_pending().unwrap();
            rival.reserve_append(request(99), b"rival").unwrap();
        }
    }

    impl StorageBackend for FaultyBackend {
        fn initialize(&self) -> Result<(), StorageError> {
            self.inner.initialize()
        }

        fn get(&self, namespace: &str, key: &str) -> Result<Option<StorageRecord>, StorageError> {
            match self.due(Call::Get, key) {
                Some(_) => Err(Self::injected(Call::Get)),
                None => self.inner.get(namespace, key),
            }
        }

        fn put(&self, input: StoragePutInput) -> Result<StorageRecord, StorageError> {
            match self.due(Call::Put, &input.key) {
                None => self.inner.put(input),
                Some(Effect::Refuse) => Err(Self::injected(Call::Put)),
                Some(Effect::LandThenRefuse) => {
                    self.inner.put(input)?;
                    Err(Self::injected(Call::Put))
                }
                Some(Effect::Supersede) => {
                    self.take_over();
                    Err(Self::injected(Call::Put))
                }
                Some(Effect::LandThenConflict) => {
                    let (namespace, key) = (input.namespace.clone(), input.key.clone());
                    self.inner.put(input)?;
                    Err(StorageError::Conflict {
                        namespace,
                        key,
                        expected_revision: None,
                        actual_revision: None,
                    })
                }
                Some(Effect::Overtake) => {
                    self.take_over();
                    self.inner.put(input)
                }
                Some(Effect::Touch) => {
                    let current = self.inner.get(&input.namespace, &input.key)?.unwrap();
                    self.inner.put(
                        put_input(input.key.clone(), STATE_CONTENT_TYPE, current.body)?
                            .with_if_revision(Some(current.revision)),
                    )?;
                    self.inner.put(input)
                }
            }
        }

        fn delete(
            &self,
            namespace: &str,
            key: &str,
            if_revision: Option<&Revision>,
        ) -> Result<(), StorageError> {
            self.inner.delete(namespace, key, if_revision)
        }

        fn list(
            &self,
            namespace: &str,
            options: StorageListOptions,
        ) -> Result<StoragePage, StorageError> {
            self.inner.list(namespace, options)
        }

        fn stat(&self, namespace: &str, key: &str) -> Result<Option<StorageStat>, StorageError> {
            self.inner.stat(namespace, key)
        }

        fn acquire_lease(
            &self,
            name: &str,
            ttl_ms: u64,
        ) -> Result<Option<StorageLease>, StorageError> {
            self.inner.acquire_lease(name, ttl_ms)
        }
    }

    fn faulty() -> FaultyBackend {
        let backend = FaultyBackend::default();
        ChannelStore::new(&backend, channel_id())
            .initialize()
            .unwrap();
        backend
    }

    fn append(store: &ChannelStore<'_>, byte: u8) -> Result<EncryptedMessage, ChannelStoreError> {
        let (cmk, signing_key) = keys();
        store.append(request(byte), &[byte], &cmk, &signing_key)
    }

    /// The channel is free: the next append takes `sequence` and commits.
    fn assert_next_append(store: &ChannelStore<'_>, sequence: u64) {
        let message = append(store, 2).unwrap();
        assert_eq!(message.header().fields().sequence(), Sequence(sequence));
        assert_eq!(store.state().unwrap().pending_header, None);
    }

    fn pending_sequence(store: &ChannelStore<'_>) -> Option<Sequence> {
        store
            .state()
            .unwrap()
            .pending_header
            .map(|header| header.fields().sequence())
    }

    fn stored_count(store: &ChannelStore<'_>) -> usize {
        store.read_messages(Sequence(0), 10).unwrap().messages.len()
    }

    #[test]
    fn a_failed_message_write_gives_the_reservation_back() {
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        backend.arm([fault(Call::Put, MESSAGE_KEY, 0, Effect::Refuse)]);
        assert!(matches!(
            append(&store, 1),
            Err(ChannelStoreError::Storage(_))
        ));
        assert_eq!(pending_sequence(&store), None);
        assert_eq!(stored_count(&store), 0);
        // The failed sequence stays consumed.
        assert_next_append(&store, 1);
    }

    #[test]
    fn a_commit_that_cannot_read_the_state_gives_the_reservation_back() {
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        // Read 0 is the reservation's; read 1 is the commit's.
        backend.arm([fault(Call::Get, STATE_KEY, 1, Effect::Refuse)]);
        assert!(matches!(
            append(&store, 1),
            Err(ChannelStoreError::Storage(_))
        ));
        assert_next_append(&store, 1);
    }

    #[test]
    fn a_stored_message_is_finished_not_abandoned_when_clearing_fails() {
        for effect in [Effect::Refuse, Effect::LandThenRefuse] {
            let backend = faulty();
            let store = ChannelStore::new(&backend, channel_id());
            // Put 0 reserves; put 1 clears the pending header.
            backend.arm([fault(Call::Put, STATE_KEY, 1, effect)]);
            let message = append(&store, 1).unwrap();
            assert!(store.read_messages(Sequence(0), 10).unwrap().messages == vec![message]);
            assert_eq!(pending_sequence(&store), None);
            store.acknowledge(b"receiver", Sequence(0)).unwrap();
            assert_next_append(&store, 1);
        }
    }

    #[test]
    fn a_message_write_that_lands_but_reports_failure_is_finished() {
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        backend.arm([fault(Call::Put, MESSAGE_KEY, 0, Effect::LandThenRefuse)]);
        let message = append(&store, 1).unwrap();
        assert!(store.read_messages(Sequence(0), 10).unwrap().messages == vec![message]);
        assert_next_append(&store, 1);
    }

    #[test]
    fn a_stored_message_that_cannot_be_finished_stays_readable_and_pending() {
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        backend.arm([
            fault(Call::Put, STATE_KEY, 1, Effect::Refuse),
            fault(Call::Put, STATE_KEY, 0, Effect::Refuse),
        ]);
        let Err(ChannelStoreError::ReservationNotReleased { sequence, .. }) = append(&store, 1)
        else {
            panic!("both failures are reported");
        };
        assert_eq!(sequence, Sequence(0));
        assert_eq!(pending_sequence(&store), Some(Sequence(0)));
        assert_eq!(stored_count(&store), 1);
        // Recovery: clearing the marker loses nothing.
        assert!(store.abandon_pending_at(sequence).unwrap());
        assert_eq!(stored_count(&store), 1);
        assert_next_append(&store, 1);
    }

    #[test]
    fn another_writer_s_reservation_is_left_alone() {
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        backend.arm([fault(Call::Put, MESSAGE_KEY, 0, Effect::Supersede)]);
        assert!(matches!(
            append(&store, 1),
            Err(ChannelStoreError::Storage(_))
        ));
        let rival = store.state().unwrap().pending_header.unwrap();
        assert_eq!(rival.fields().message_id(), [99; 16]);
        // And an append that never got a reservation touches nothing.
        assert!(matches!(
            append(&store, 3),
            Err(ChannelStoreError::PendingAppend(_))
        ));
        assert_eq!(store.state().unwrap().pending_header, Some(rival));
    }

    #[test]
    fn a_refused_abandon_reports_both_failures_and_can_be_recovered() {
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        backend.arm([
            fault(Call::Put, MESSAGE_KEY, 0, Effect::Refuse),
            fault(Call::Put, STATE_KEY, 1, Effect::Refuse),
        ]);
        let Err(error) = append(&store, 1) else {
            panic!("the append fails");
        };
        assert_eq!(profile::channel_store_error_code(&error), "storage_error");
        let text = error.to_string();
        assert!(
            text.contains("sequence 0 was not released"),
            "unexpected: {text}"
        );
        assert!(matches!(
            error,
            ChannelStoreError::ReservationNotReleased { ref cause, ref release, .. }
                if matches!(**cause, ChannelStoreError::Storage(_))
                    && matches!(**release, ChannelStoreError::Storage(_))
        ));
        assert_eq!(pending_sequence(&store), Some(Sequence(0)));
        assert!(store.abandon_pending().unwrap().is_some());
        assert_next_append(&store, 1);
    }

    #[test]
    fn an_unreadable_message_slot_is_not_abandoned() {
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        backend.arm([
            fault(Call::Put, MESSAGE_KEY, 0, Effect::LandThenRefuse),
            fault(Call::Get, MESSAGE_KEY, 0, Effect::Refuse),
        ]);
        assert!(matches!(
            append(&store, 1),
            Err(ChannelStoreError::ReservationNotReleased { .. })
        ));
        assert_eq!(pending_sequence(&store), Some(Sequence(0)));
        assert_eq!(stored_count(&store), 1);
    }

    #[test]
    fn a_slot_holding_other_bytes_is_not_abandoned() {
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        backend
            .put(
                put_input(
                    message_record_key(channel_id(), Sequence(0)),
                    MESSAGE_CONTENT_TYPE,
                    b"someone else's".to_vec(),
                )
                .unwrap(),
            )
            .unwrap();
        assert!(matches!(
            append(&store, 1),
            Err(ChannelStoreError::ReservationNotReleased { ref release, .. })
                if matches!(**release, ChannelStoreError::ConflictingRecord("message"))
        ));
        assert_eq!(pending_sequence(&store), Some(Sequence(0)));
    }

    // -----------------------------------------------------------------
    // A reservation that lands but reports failure, and a pending mark
    // left over a stored message (#22733).
    // -----------------------------------------------------------------

    fn assert_injected(result: Result<EncryptedMessage, ChannelStoreError>, operation: &str) {
        match result {
            Err(ChannelStoreError::Storage(StorageError::Backend { message })) => {
                assert_eq!(message, format!("injected {operation} fault"));
            }
            Err(other) => panic!("unexpected error: {other}"),
            Ok(_) => panic!("the append fails"),
        }
    }

    #[test]
    fn a_reservation_that_lands_but_reports_failure_is_used() {
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        backend.arm([fault(Call::Put, STATE_KEY, 0, Effect::LandThenRefuse)]);
        let message = append(&store, 1).unwrap();
        assert_eq!(message.header().fields().message_id(), [1; 16]);
        assert_eq!(message.header().fields().sequence(), Sequence(0));
        let (cmk, signing_key) = keys();
        assert_eq!(
            decrypt_message(&message, &cmk, &signing_key.public_key()).unwrap(),
            [1]
        );
        assert!(store.read_messages(Sequence(0), 10).unwrap().messages == vec![message]);
        let state = store.state().unwrap();
        assert_eq!(state.next_sequence, Sequence(1));
        assert_eq!(state.pending_header, None);
        assert_next_append(&store, 1);
    }

    #[test]
    fn a_recovered_reservation_is_still_given_back_if_the_commit_fails() {
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        backend.arm([
            fault(Call::Put, STATE_KEY, 0, Effect::LandThenRefuse),
            fault(Call::Put, MESSAGE_KEY, 0, Effect::Refuse),
        ]);
        assert_injected(append(&store, 1), "put");
        assert_eq!(pending_sequence(&store), None);
        assert_eq!(stored_count(&store), 0);
        assert_next_append(&store, 1);
    }

    #[test]
    fn a_reservation_that_did_not_land_returns_the_original_error() {
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        let before = records(&backend.inner);
        backend.arm([fault(Call::Put, STATE_KEY, 0, Effect::Refuse)]);
        assert_injected(append(&store, 1), "put");
        assert_eq!(records(&backend.inner), before);
        assert_next_append(&store, 0);
    }

    #[test]
    fn a_failed_reservation_does_not_adopt_another_writer_s_header() {
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        backend.arm([fault(Call::Put, STATE_KEY, 0, Effect::Supersede)]);
        assert_injected(append(&store, 1), "put");
        let rival = store.state().unwrap().pending_header.unwrap();
        assert_eq!(rival.fields().message_id(), [99; 16]);
        assert_eq!(stored_count(&store), 0);
    }

    #[test]
    fn an_unreadable_state_after_a_failed_reservation_returns_the_original_error() {
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        // Read 0 is the reservation's; read 1 is the one look afterwards.
        backend.arm([
            fault(Call::Put, STATE_KEY, 0, Effect::LandThenRefuse),
            fault(Call::Get, STATE_KEY, 1, Effect::Refuse),
        ]);
        assert_injected(append(&store, 1), "put");
        assert_eq!(pending_sequence(&store), Some(Sequence(0)));
        assert_eq!(stored_count(&store), 0);
    }

    /// Append `1` so that its message is stored and its mark is not cleared.
    fn leave_pending_over_its_message(backend: &FaultyBackend) {
        let store = ChannelStore::new(backend, channel_id());
        backend.arm([
            fault(Call::Put, STATE_KEY, 1, Effect::Refuse),
            fault(Call::Put, STATE_KEY, 0, Effect::Refuse),
        ]);
        assert!(matches!(
            append(&store, 1),
            Err(ChannelStoreError::ReservationNotReleased { .. })
        ));
        assert_eq!(pending_sequence(&store), Some(Sequence(0)));
        assert_eq!(stored_count(&store), 1);
    }

    #[test]
    fn the_next_append_clears_a_mark_left_over_a_stored_message() {
        let backend = faulty();
        leave_pending_over_its_message(&backend);
        let store = ChannelStore::new(&backend, channel_id());
        let first = store.read_messages(Sequence(0), 10).unwrap().messages;
        let second = append(&store, 2).unwrap();
        assert_eq!(second.header().fields().sequence(), Sequence(1));
        let messages = store.read_messages(Sequence(0), 10).unwrap().messages;
        assert!(messages == vec![first[0].clone(), second]);
        assert_eq!(pending_sequence(&store), None);
    }

    #[test]
    fn the_separate_reserve_does_not_clear_a_leftover_mark() {
        let backend = faulty();
        leave_pending_over_its_message(&backend);
        let store = ChannelStore::new(&backend, channel_id());
        assert!(matches!(
            store.reserve_append(request(2), b"next"),
            Err(ChannelStoreError::PendingAppend(_))
        ));
        assert_eq!(pending_sequence(&store), Some(Sequence(0)));
    }

    #[test]
    fn a_mark_over_an_empty_or_different_slot_still_refuses() {
        let (cmk, signing_key) = keys();
        // What a slot can hold other than the pending header's message: the
        // header differs in its message id, or only in its digest.
        let message_for = |header: &MessageHeader, id: u8, plaintext: &[u8]| {
            let other = prepare_message_header_with_hash(
                MessageFields::new(
                    [id; 16],
                    header.fields().timestamp_ns(),
                    b"originator".to_vec(),
                    channel_id(),
                    header.fields().sequence(),
                    KeyEpoch(3),
                    "text/plain".to_owned(),
                ),
                plaintext_hash(plaintext),
            );
            let message =
                encrypt_message_with_header(other, plaintext, &cmk, &signing_key).unwrap();
            encode_message(&message).unwrap()
        };
        for case in 0..5 {
            let backend = faulty();
            let store = ChannelStore::new(&backend, channel_id());
            let header = store.reserve_append(request(1), b"pending").unwrap();
            let slot = match case {
                0 => None,
                1 => Some((MESSAGE_CONTENT_TYPE, message_for(&header, 8, b"pending"))),
                2 => Some((MESSAGE_CONTENT_TYPE, message_for(&header, 1, b"changed"))),
                3 => Some((MESSAGE_CONTENT_TYPE, b"not a message".to_vec())),
                _ => Some((GRANT_CONTENT_TYPE, message_for(&header, 1, b"pending"))),
            };
            if let Some((content_type, body)) = slot {
                let key = message_record_key(channel_id(), Sequence(0));
                backend
                    .put(put_input(key, content_type, body).unwrap())
                    .unwrap();
            }
            let before = records(&backend.inner);
            assert!(
                matches!(
                    append(&store, 2),
                    Err(ChannelStoreError::PendingAppend(ref pending)) if **pending == header
                ),
                "case {case}"
            );
            assert_eq!(records(&backend.inner), before, "case {case}");
        }
    }

    #[test]
    fn a_mark_is_not_cleared_when_its_slot_cannot_be_read() {
        let backend = faulty();
        leave_pending_over_its_message(&backend);
        let store = ChannelStore::new(&backend, channel_id());
        backend.arm([fault(Call::Get, MESSAGE_KEY, 0, Effect::Refuse)]);
        assert!(matches!(
            append(&store, 2),
            Err(ChannelStoreError::PendingAppend(_))
        ));
        assert_eq!(pending_sequence(&store), Some(Sequence(0)));
        assert_next_append(&store, 1);
    }

    #[test]
    fn a_failed_clear_of_a_leftover_mark_reports_it_and_writes_nothing() {
        let backend = faulty();
        leave_pending_over_its_message(&backend);
        let store = ChannelStore::new(&backend, channel_id());
        let before = records(&backend.inner);
        backend.arm([fault(Call::Put, STATE_KEY, 0, Effect::Refuse)]);
        assert_injected(append(&store, 2), "put");
        assert_eq!(records(&backend.inner), before);
        assert_next_append(&store, 1);
    }

    #[test]
    fn clearing_a_leftover_mark_does_not_overwrite_a_concurrent_writer() {
        let backend = faulty();
        leave_pending_over_its_message(&backend);
        let store = ChannelStore::new(&backend, channel_id());
        backend.arm([fault(Call::Put, STATE_KEY, 0, Effect::Overtake)]);
        assert!(matches!(
            append(&store, 2),
            Err(ChannelStoreError::PendingAppend(ref pending))
                if pending.fields().message_id() == [99; 16]
        ));
        let state = store.state().unwrap();
        assert_eq!(state.next_sequence, Sequence(2));
        assert_eq!(
            state.pending_header.unwrap().fields().message_id(),
            [99; 16]
        );
        assert_eq!(stored_count(&store), 1);
    }

    #[test]
    fn clearing_a_leftover_mark_rereads_after_a_revision_change() {
        let backend = faulty();
        leave_pending_over_its_message(&backend);
        let store = ChannelStore::new(&backend, channel_id());
        backend.arm([fault(Call::Put, STATE_KEY, 0, Effect::Touch)]);
        assert_next_append(&store, 1);
        assert_eq!(stored_count(&store), 2);
    }

    #[test]
    fn a_conflict_on_the_reservation_write_is_not_adopted() {
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        backend.arm([fault(Call::Put, STATE_KEY, 0, Effect::LandThenConflict)]);
        assert!(matches!(
            append(&store, 1),
            Err(ChannelStoreError::PendingAppend(_))
        ));
        assert_eq!(pending_sequence(&store), Some(Sequence(0)));
        assert_eq!(stored_count(&store), 0);
    }

    /// Reserve `request(1)`, put `slot` at its sequence, and check that an
    /// append under `next` refuses and changes nothing.
    fn assert_mark_stays(next: AppendRequest, slot: impl FnOnce(&MessageHeader) -> Vec<u8>) {
        let (cmk, signing_key) = keys();
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        let header = store.reserve_append(request(1), b"pending").unwrap();
        backend
            .put(
                put_input(
                    message_record_key(channel_id(), Sequence(0)),
                    MESSAGE_CONTENT_TYPE,
                    slot(&header),
                )
                .unwrap(),
            )
            .unwrap();
        let before = records(&backend.inner);
        assert!(matches!(
            store.append(next, b"next", &cmk, &signing_key),
            Err(ChannelStoreError::PendingAppend(ref pending)) if **pending == header
        ));
        assert_eq!(records(&backend.inner), before);
    }

    /// The genuine encoded message for `header`.
    fn encoded_message(header: &MessageHeader) -> Vec<u8> {
        let (cmk, signing_key) = keys();
        let message =
            encrypt_message_with_header(header.clone(), b"pending", &cmk, &signing_key).unwrap();
        encode_message(&message).unwrap()
    }

    #[test]
    fn a_leftover_slot_with_a_bad_signature_keeps_its_mark() {
        assert_mark_stays(request(2), |header| {
            let mut bytes = encoded_message(header);
            // The signature is the last 64 bytes of D18M.
            *bytes.last_mut().unwrap() ^= 1;
            bytes
        });
    }

    #[test]
    fn a_leftover_slot_with_a_bad_body_keeps_its_mark() {
        // The last tag byte, then the last ciphertext byte before the
        // 16-byte tag. Neither is covered by the signature.
        for from_end in [65, 81] {
            assert_mark_stays(request(2), |header| {
                let mut bytes = encoded_message(header);
                let index = bytes.len() - from_end;
                bytes[index] ^= 1;
                bytes
            });
        }
    }

    #[test]
    fn a_leftover_slot_from_another_epoch_keeps_its_mark() {
        let next = AppendRequest {
            key_epoch: KeyEpoch(4),
            ..request(2)
        };
        assert_mark_stays(next, encoded_message);
    }

    /// Reserve through the split API and encrypt, as a broker does.
    fn split_message(store: &ChannelStore<'_>) -> EncryptedMessage {
        let (cmk, signing_key) = keys();
        let header = store
            .reserve_append_with_hash(request(1), plaintext_hash(b"split"))
            .unwrap();
        encrypt_message_with_header(header, b"split", &cmk, &signing_key).unwrap()
    }

    #[test]
    fn a_split_commit_overtaken_before_its_clear_succeeds() {
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        let message = split_message(&store);
        let public_key = keys().1.public_key();
        // The next state write is the commit's clear.
        backend.arm([fault(Call::Put, STATE_KEY, 0, Effect::Overtake)]);
        assert!(store.commit_encrypted(&message, &public_key).unwrap() == message);
        let rival = store.state().unwrap().pending_header.unwrap();
        assert_eq!(rival.fields().message_id(), [99; 16]);
    }

    #[test]
    fn a_split_commit_retry_succeeds_after_a_later_append_cleared_its_mark() {
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        let message = split_message(&store);
        let public_key = keys().1.public_key();
        backend.arm([fault(Call::Put, STATE_KEY, 0, Effect::Refuse)]);
        assert!(store.commit_encrypted(&message, &public_key).is_err());
        // A later append finishes it and reserves anew.
        append(&store, 2).unwrap();
        let newer = store.reserve_append(request(3), b"newer").unwrap();
        assert!(store.commit_encrypted(&message, &public_key).unwrap() == message);
        assert_eq!(store.state().unwrap().pending_header, Some(newer));
    }

    #[test]
    fn a_split_commit_over_other_stored_bytes_is_still_a_mismatch() {
        let backend = faulty();
        let store = ChannelStore::new(&backend, channel_id());
        let message = split_message(&store);
        let (_, signing_key) = keys();
        let other = encrypt_message_with_header(
            message.header().clone(),
            b"split",
            &ChannelMasterKey::from_bytes([0x5b; 32]),
            &signing_key,
        )
        .unwrap();
        store
            .commit_encrypted(&other, &signing_key.public_key())
            .unwrap();
        store.reserve_append(request(3), b"newer").unwrap();
        assert!(matches!(
            store.commit_encrypted(&message, &signing_key.public_key()),
            Err(ChannelStoreError::PendingHeaderMismatch)
        ));
    }
}
