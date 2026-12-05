package com.codingadventures.boardvmprotocol;

/** COBS block encoder and decoder, excluding the frame delimiter. */
public final class Cobs {
    private Cobs() {}

    public static byte[] encode(byte[] input, int offset, int length, Limits limits) {
        Bounds.check(input, offset, length);
        if (limits == null) {
            throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, -1, 0);
        }
        if (length > limits.maxRawFrameBytes()) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, offset, length);
        }
        int capacity = Limits.checkedBound((long) length + length / 254 + 1);
        byte[] output = new byte[capacity];
        int read = offset;
        int end = offset + length;
        int write = 1;
        int codeIndex = 0;
        int code = 1;

        while (read < end) {
            int octet = Byte.toUnsignedInt(input[read]);
            if (octet == 0) {
                output[codeIndex] = (byte) code;
                codeIndex = write++;
                code = 1;
                read++;
            } else {
                output[write++] = input[read++];
                code++;
                if (code == 0xFF) {
                    output[codeIndex] = (byte) code;
                    if (read == end) {
                        return copyOf(output, write);
                    }
                    codeIndex = write++;
                    code = 1;
                }
            }
        }
        output[codeIndex] = (byte) code;
        return copyOf(output, write);
    }

    public static byte[] decode(byte[] input, int offset, int length, Limits limits) {
        Bounds.check(input, offset, length);
        if (limits == null) {
            throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, -1, 0);
        }
        if (length == 0) {
            throw new ProtocolException(ProtocolException.Code.INVALID_COBS, offset, 0);
        }
        if (length > limits.maxWireFrameBytes()) {
            throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, offset, length);
        }
        byte[] output = new byte[Math.min(length, limits.maxRawFrameBytes())];
        int read = offset;
        int end = offset + length;
        int write = 0;
        while (read < end) {
            int codeOffset = read;
            int code = Byte.toUnsignedInt(input[read++]);
            if (code == 0) {
                throw new ProtocolException(ProtocolException.Code.INVALID_COBS, codeOffset, 0);
            }
            int dataLength = code - 1;
            if (dataLength > end - read) {
                throw new ProtocolException(ProtocolException.Code.INVALID_COBS, codeOffset, code);
            }
            if ((long) write + dataLength > output.length) {
                throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, codeOffset, dataLength);
            }
            for (int i = 0; i < dataLength; i++) {
                byte current = input[read++];
                if (current == 0) {
                    throw new ProtocolException(ProtocolException.Code.INVALID_COBS, read - 1, 0);
                }
                output[write++] = current;
            }
            if (code < 0xFF && read < end) {
                if (write >= output.length) {
                    throw new ProtocolException(ProtocolException.Code.LIMIT_EXCEEDED, read, 1);
                }
                output[write++] = 0;
            }
        }
        return copyOf(output, write);
    }

    private static byte[] copyOf(byte[] bytes, int length) {
        byte[] result = new byte[length];
        System.arraycopy(bytes, 0, result, 0, length);
        return result;
    }
}
