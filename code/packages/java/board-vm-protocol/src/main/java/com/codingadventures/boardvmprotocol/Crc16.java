package com.codingadventures.boardvmprotocol;

/** CRC-16/CCITT-FALSE as specified by BVM01. */
public final class Crc16 {
    private Crc16() {}

    public static int compute(byte[] bytes) {
        if (bytes == null) {
            throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, -1, 0);
        }
        return compute(bytes, 0, bytes.length);
    }

    public static int compute(byte[] bytes, int offset, int length) {
        Bounds.check(bytes, offset, length);
        int crc = 0xFFFF;
        for (int i = offset; i < offset + length; i++) {
            crc ^= Byte.toUnsignedInt(bytes[i]) << 8;
            for (int bit = 0; bit < 8; bit++) {
                crc = (crc & 0x8000) != 0 ? ((crc << 1) ^ 0x1021) & 0xFFFF : (crc << 1) & 0xFFFF;
            }
        }
        return crc;
    }
}
