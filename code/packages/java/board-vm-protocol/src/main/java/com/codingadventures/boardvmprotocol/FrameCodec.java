package com.codingadventures.boardvmprotocol;

/** BVM01 v1 raw-frame and COBS wire-frame codec. */
public final class FrameCodec {
    private static final int FIXED_RAW_HEADER_BYTES = 5;
    private static final int CRC_BYTES = 2;
    private static final int SUPPORTED_VERSION = 1;
    private static final int RESERVED_FLAG_MASK = 0xF8;

    private FrameCodec() {}

    public static byte[] encodeFrame(Frame frame, Limits limits) {
        byte[] raw = encodeRawFrame(frame, limits);
        int encodedLengthBound = Limits.checkedBound((long) raw.length + raw.length / 254 + 1);
        if ((long) encodedLengthBound + 1 > limits.maxWireFrameBytes()) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, -1, encodedLengthBound + 1L);
        }
        byte[] encoded = Cobs.encode(raw, 0, raw.length, limits);
        int wireLength = Limits.checkedBound((long) encoded.length + 1);
        if (wireLength > limits.maxWireFrameBytes()) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, -1, wireLength);
        }
        byte[] wire = new byte[wireLength];
        System.arraycopy(encoded, 0, wire, 0, encoded.length);
        wire[wireLength - 1] = 0;
        return wire;
    }

    /** Encode raw frame bytes including their trailing little-endian CRC. */
    public static byte[] encodeRawFrame(Frame frame, Limits limits) {
        if (frame == null || limits == null) {
            throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, -1, 0);
        }
        validateVersionAndFlags(frame.version(), frame.flags(), -1);
        int payloadLength = frame.payloadLength();
        if (payloadLength > limits.maxPayloadBytes()) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, -1, payloadLength);
        }
        byte[] length = Uleb128.encodeU32(payloadLength);
        int rawLength = Limits.checkedBound((long) FIXED_RAW_HEADER_BYTES + length.length
                + payloadLength + CRC_BYTES);
        if (rawLength > limits.maxRawFrameBytes()) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, -1, rawLength);
        }
        byte[] raw = new byte[rawLength];
        int cursor = 0;
        raw[cursor++] = (byte) frame.version();
        raw[cursor++] = (byte) frame.flags();
        raw[cursor++] = (byte) frame.messageType();
        raw[cursor++] = (byte) frame.requestId();
        raw[cursor++] = (byte) (frame.requestId() >>> 8);
        System.arraycopy(length, 0, raw, cursor, length.length);
        cursor += length.length;
        frame.copyPayloadTo(raw, cursor);
        int crc = Crc16.compute(raw, 0, rawLength - CRC_BYTES);
        raw[rawLength - CRC_BYTES] = (byte) crc;
        raw[rawLength - 1] = (byte) (crc >>> 8);
        return raw;
    }

    /** Decode a COBS block terminated by exactly one final zero byte. */
    public static Frame decodeFrame(byte[] wire, int offset, int length, Limits limits) {
        Bounds.check(wire, offset, length);
        if (limits == null) {
            throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, -1, 0);
        }
        if (length == 0) {
            throw new ProtocolException(ProtocolException.Code.INPUT_TOO_SHORT, offset, 0);
        }
        if (length > limits.maxWireFrameBytes()) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, offset, length);
        }
        if (wire[offset + length - 1] != 0) {
            throw new ProtocolException(ProtocolException.Code.MISSING_TERMINATOR, offset + length, 0);
        }
        if (length == 1) {
            throw new ProtocolException(ProtocolException.Code.INVALID_COBS, offset, 0);
        }
        for (int i = 0; i < length - 1; i++) {
            if (wire[offset + i] == 0) {
                throw new ProtocolException(ProtocolException.Code.INVALID_COBS, offset + i, 0);
            }
        }
        byte[] raw = Cobs.decode(wire, offset, length - 1, limits);
        return decodeRawFrame(raw, 0, raw.length, limits);
    }

    /** Decode raw frame bytes including the trailing little-endian CRC. */
    public static Frame decodeRawFrame(byte[] raw, int offset, int length, Limits limits) {
        Bounds.check(raw, offset, length);
        if (limits == null) {
            throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, -1, 0);
        }
        if (length < FIXED_RAW_HEADER_BYTES + 1 + CRC_BYTES) {
            throw new ProtocolException(ProtocolException.Code.INPUT_TOO_SHORT, offset, length);
        }
        if (length > limits.maxRawFrameBytes()) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, offset, length);
        }

        int bodyLength = length - CRC_BYTES;
        int actualCrc = Crc16.compute(raw, offset, bodyLength);
        int expectedCrc = Byte.toUnsignedInt(raw[offset + bodyLength])
                | Byte.toUnsignedInt(raw[offset + bodyLength + 1]) << 8;
        if (actualCrc != expectedCrc) {
            throw new ProtocolException(ProtocolException.Code.BAD_CRC, offset + bodyLength, expectedCrc);
        }

        int version = Byte.toUnsignedInt(raw[offset]);
        int flags = Byte.toUnsignedInt(raw[offset + 1]);
        validateVersionAndFlags(version, flags, offset);

        int messageType = Byte.toUnsignedInt(raw[offset + 2]);
        int requestId = Byte.toUnsignedInt(raw[offset + 3])
                | Byte.toUnsignedInt(raw[offset + 4]) << 8;
        int lengthOffset = offset + FIXED_RAW_HEADER_BYTES;
        Uleb128.Decoding payloadLength = Uleb128.decodeU32(raw, lengthOffset,
                bodyLength - FIXED_RAW_HEADER_BYTES);
        if (payloadLength.value() > limits.maxPayloadBytes()) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, lengthOffset,
                    payloadLength.value());
        }
        long payloadOffsetLong = (long) lengthOffset + payloadLength.bytesConsumed();
        long expectedEnd = payloadOffsetLong + payloadLength.value();
        if (expectedEnd != (long) offset + bodyLength) {
            throw new ProtocolException(ProtocolException.Code.PAYLOAD_LENGTH_MISMATCH,
                    lengthOffset, payloadLength.value());
        }
        int payloadOffset = (int) payloadOffsetLong;
        int count = (int) payloadLength.value();
        byte[] payload = new byte[count];
        System.arraycopy(raw, payloadOffset, payload, 0, count);
        return new Frame(version, flags, messageType, requestId, payload, limits);
    }

    private static void validateVersionAndFlags(int version, int flags, int offset) {
        if (version != SUPPORTED_VERSION) {
            throw new ProtocolException(ProtocolException.Code.UNSUPPORTED_VERSION, offset, version);
        }
        if ((flags & RESERVED_FLAG_MASK) != 0) {
            throw new ProtocolException(ProtocolException.Code.RESERVED_FLAGS,
                    offset < 0 ? -1 : offset + 1, flags & RESERVED_FLAG_MASK);
        }
    }
}
