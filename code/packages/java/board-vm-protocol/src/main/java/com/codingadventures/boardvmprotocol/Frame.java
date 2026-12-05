package com.codingadventures.boardvmprotocol;

/** Immutable structural Board VM frame. */
public final class Frame {
    private final int version;
    private final int flags;
    private final int messageType;
    private final int requestId;
    private final byte[] payload;

    public Frame(int version, int flags, int messageType, int requestId, byte[] payload, Limits limits) {
        if (limits == null || payload == null) {
            throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, -1, 0);
        }
        checkU8(version);
        checkU8(flags);
        checkU8(messageType);
        if (requestId < 0 || requestId > 0xFFFF) {
            throw new ProtocolException(ProtocolException.Code.OUT_OF_RANGE, -1, requestId);
        }
        if (payload.length > limits.maxPayloadBytes()) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, -1, payload.length);
        }
        this.version = version;
        this.flags = flags;
        this.messageType = messageType;
        this.requestId = requestId;
        this.payload = new byte[payload.length];
        System.arraycopy(payload, 0, this.payload, 0, payload.length);
    }

    private static void checkU8(int value) {
        if (value < 0 || value > 0xFF) {
            throw new ProtocolException(ProtocolException.Code.OUT_OF_RANGE, -1, value);
        }
    }

    public int version() {
        return version;
    }

    public int flags() {
        return flags;
    }

    public int messageType() {
        return messageType;
    }

    public int requestId() {
        return requestId;
    }

    public byte[] payload() {
        byte[] copy = new byte[payload.length];
        System.arraycopy(payload, 0, copy, 0, payload.length);
        return copy;
    }

    int payloadLength() {
        return payload.length;
    }

    void copyPayloadTo(byte[] destination, int offset) {
        System.arraycopy(payload, 0, destination, offset, payload.length);
    }
}
