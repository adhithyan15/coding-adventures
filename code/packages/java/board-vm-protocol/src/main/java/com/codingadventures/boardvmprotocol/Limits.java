package com.codingadventures.boardvmprotocol;

/** Immutable bounds applied before codec copies and allocations. */
public final class Limits {
    public static final int ABSOLUTE_MAX_PAYLOAD_BYTES = 0xFFFF;
    private final int maxPayloadBytes;
    private final int maxStringBytes;
    private final int maxCollectionElements;

    public Limits(int maxPayloadBytes, int maxStringBytes, int maxCollectionElements) {
        if (maxPayloadBytes < 0 || maxPayloadBytes > ABSOLUTE_MAX_PAYLOAD_BYTES
                || maxStringBytes < 0 || maxStringBytes > maxPayloadBytes
                || maxCollectionElements < 0) {
            throw new ProtocolException(ProtocolException.Code.OUT_OF_RANGE, -1, 0);
        }
        this.maxPayloadBytes = maxPayloadBytes;
        this.maxStringBytes = maxStringBytes;
        this.maxCollectionElements = maxCollectionElements;
    }

    public static Limits defaults() {
        return new Limits(ABSOLUTE_MAX_PAYLOAD_BYTES, ABSOLUTE_MAX_PAYLOAD_BYTES,
                ABSOLUTE_MAX_PAYLOAD_BYTES);
    }

    public int maxPayloadBytes() {
        return maxPayloadBytes;
    }

    public int maxStringBytes() {
        return maxStringBytes;
    }

    public int maxCollectionElements() {
        return maxCollectionElements;
    }

    public int maxRawFrameBytes() {
        return checkedBound((long) maxPayloadBytes + 12);
    }

    public int maxWireFrameBytes() {
        int raw = maxRawFrameBytes();
        return checkedBound((long) raw + raw / 254 + 2);
    }

    static int checkedBound(long value) {
        if (value < 0 || value > Integer.MAX_VALUE) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, -1, value);
        }
        return (int) value;
    }
}
