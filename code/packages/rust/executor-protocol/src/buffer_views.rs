//! Borrowed byte payloads for existing MX03 buffer transfers.

use crate::{MessageKind, WireError};
use compute_ir::BufferId;

/// Borrowed fields of an MX03 `UploadBuffer` request.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct UploadBufferView<'a> {
    /// Executor-local destination buffer ID.
    pub buffer: BufferId,
    /// Destination byte offset. Adding the data length fits in `u64`.
    pub offset: u64,
    /// Data exactly as carried by the request.
    pub data: &'a [u8],
}

/// Borrowed fields of an MX03 `BufferData` response.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct BufferDataView<'a> {
    /// Executor-local buffer ID echoed by the response.
    pub buffer: BufferId,
    /// Data exactly as carried by the response.
    pub data: &'a [u8],
}

/// A typed refusal while inspecting a buffer transfer payload.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum BufferViewError {
    /// The outer frame is in the wrong direction for this view.
    WrongKind {
        /// Required V1 frame kind.
        expected: MessageKind,
        /// Supplied frame kind.
        actual: MessageKind,
    },
    /// The inner payload does not match the required wire format.
    Wire(WireError),
    /// The data and its prefix cannot fit a Rust byte slice.
    DataLengthOverflow {
        /// Bytes preceding the data.
        prefix_len: usize,
        /// Data byte length declared on the wire.
        data_len: u64,
    },
    /// The declared data length exceeds the caller's inclusive cap.
    DataLimitExceeded {
        /// Data byte length declared on the wire.
        data_len: u64,
        /// Largest data byte length allowed by the caller.
        max_data_len: u64,
    },
    /// The end of the upload's destination byte range overflows `u64`.
    UploadOffsetOverflow {
        /// Destination byte offset.
        offset: u64,
        /// Data byte length declared on the wire.
        data_len: u64,
    },
}

impl From<WireError> for BufferViewError {
    fn from(error: WireError) -> Self {
        Self::Wire(error)
    }
}
