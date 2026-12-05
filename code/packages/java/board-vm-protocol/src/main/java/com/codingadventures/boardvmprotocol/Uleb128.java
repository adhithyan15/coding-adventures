package com.codingadventures.boardvmprotocol;

/** Bounded unsigned 32-bit LEB128 operations. */
public final class Uleb128 {
    private Uleb128() {}

    public record Decoding(long value, int bytesConsumed) {}

    public static Decoding decodeU32(byte[] bytes, int offset, int length) {
        Bounds.check(bytes, offset, length);
        long value = 0;
        int consumed = 0;
        for (int shift = 0; shift < 35; shift += 7) {
            if (consumed == length) {
                throw new ProtocolException(ProtocolException.Code.TRUNCATED_ULEB, offset + consumed, 0);
            }
            int octet = Byte.toUnsignedInt(bytes[offset + consumed]);
            int payload = octet & 0x7F;
            if (shift == 28 && payload > 0x0F) {
                throw new ProtocolException(ProtocolException.Code.ULEB_OVERFLOW, offset + consumed, payload);
            }
            value |= (long) payload << shift;
            consumed++;
            if ((octet & 0x80) == 0) {
                return new Decoding(value, consumed);
            }
        }
        throw new ProtocolException(ProtocolException.Code.ULEB_OVERFLOW, offset + consumed - 1, 0);
    }

    public static byte[] encodeU32(long value) {
        if (value < 0 || value > 0xFFFF_FFFFL) {
            throw new ProtocolException(ProtocolException.Code.OUT_OF_RANGE, -1, value);
        }
        byte[] encoded = new byte[5];
        int size = 0;
        long rest = value;
        do {
            int octet = (int) (rest & 0x7F);
            rest >>>= 7;
            encoded[size++] = (byte) (rest == 0 ? octet : octet | 0x80);
        } while (rest != 0);
        byte[] result = new byte[size];
        System.arraycopy(encoded, 0, result, 0, size);
        return result;
    }
}
