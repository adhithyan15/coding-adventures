package com.codingadventures.boardvmprotocol;

final class Bounds {
    private Bounds() {}

    static void check(byte[] bytes, int offset, int length) {
        if (bytes == null || offset < 0 || length < 0 || (long) offset + length > bytes.length) {
            throw new ProtocolException(ProtocolException.Code.INVALID_ARGUMENT, offset, length);
        }
    }

    static void requireRemaining(int remaining, long required, int offset) {
        if (required < 0 || required > remaining) {
            throw new ProtocolException(ProtocolException.Code.INPUT_TOO_SHORT, offset, required);
        }
    }
}
